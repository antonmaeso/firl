use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::Wake;
use std::thread::Thread;

/// Runs a future to the end on this thread, sleeping until it is woken (so
/// a missing wake-up hangs the test instead of passing by busy polling).
fn block_on<F: Future>(f: F) -> F::Output {
    struct Unpark(Thread);
    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut f = std::pin::pin!(f);
    loop {
        if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::park();
    }
}

/// One call to an `Inbound`: who, the cert, the request.
type Call = ([u8; 32], Vec<u8>, Vec<u8>);

/// Answers `answer` (or nothing) and remembers what it was asked.
#[derive(Default)]
struct Echo {
    answer: Option<Vec<u8>>,
    calls: Mutex<Vec<Call>>,
}

impl Echo {
    fn answering(answer: &[u8]) -> Arc<Echo> {
        Arc::new(Echo {
            answer: Some(answer.to_vec()),
            ..Echo::default()
        })
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }
}

impl Inbound for Echo {
    fn answer(&self, endpoint: [u8; 32], cert: &[u8], request: &[u8]) -> Option<Vec<u8>> {
        self.calls
            .lock()
            .unwrap()
            .push((endpoint, cert.to_vec(), request.to_vec()));
        self.answer.clone()
    }
}

fn addr(endpoint: [u8; 32]) -> Address {
    Address {
        endpoint,
        relay: None,
    }
}

const A: [u8; 32] = [1; 32];
const B: [u8; 32] = [2; 32];

/// Bytes that change at every position, so a misplaced chunk shows.
fn pattern(n: usize, seed: u8) -> Vec<u8> {
    (0..n).map(|i| (i as u8).wrapping_mul(31) ^ seed).collect()
}

/// Everything one end receives until the pipe closes.
fn drain(pipe: &mut MemoryPipe) -> Vec<u8> {
    let mut all = Vec::new();
    while let Some(c) = block_on(pipe.recv()).unwrap() {
        all.extend(c);
    }
    all
}

#[test]
fn an_exchange_works_at_every_mtu() {
    for mtu in [1, 2, 3, 7, 20, 23, 185, 244, 512, 4096] {
        let net = MemoryPipeNet::new(mtu);
        let answer = pattern(3000, 9);
        let echo = Echo::answering(&answer);
        net.listen(B, echo.clone());
        let cert = pattern(150, 1);
        let request = pattern(1234, 2);
        let got = block_on(
            net.transport(A)
                .request(&addr(B), cert.clone(), request.clone()),
        )
        .unwrap();
        assert_eq!(got, answer, "mtu {mtu}");
        assert_eq!(echo.calls(), vec![(A, cert, request)], "mtu {mtu}");
    }
}

#[test]
fn empty_and_largest_frames_go_through() {
    let net = MemoryPipeNet::new(512);
    let echo = Echo::answering(&pattern(MAX_FRAME, 3));
    net.listen(B, echo.clone());
    let got = block_on(
        net.transport(A)
            .request(&addr(B), Vec::new(), pattern(MAX_FRAME, 4)),
    )
    .unwrap();
    assert_eq!(got, pattern(MAX_FRAME, 3));
    let (_, cert, request) = echo.calls().pop().unwrap();
    assert!(cert.is_empty());
    assert_eq!(request, pattern(MAX_FRAME, 4));
}

#[test]
fn the_wire_is_preamble_then_length_prefixed_frames_in_mtu_chunks() {
    let (mut caller, mut callee) = memory_pipe(5);
    block_on(async {
        let bytes = encode(PIPE_PREAMBLE, &[b"ab", b"cde"]).unwrap();
        write_chunked(&mut caller, &bytes).await.unwrap();
    });
    caller.close();
    let mut chunks = Vec::new();
    while let Some(c) = block_on(callee.recv()).unwrap() {
        assert!(c.len() <= 5);
        chunks.push(c);
    }
    assert_eq!(
        chunks.concat(),
        b"firl/1\0\0\0\x02ab\0\0\0\x03cde".to_vec(),
        "chunks are cut wherever they fall, inside a length too"
    );
}

#[test]
fn the_answerer_joins_any_split_of_the_bytes() {
    let bytes = encode(PIPE_PREAMBLE, &[b"the cert", &pattern(300, 5)]).unwrap();
    // Odd splits: one byte at a time, then uneven pieces.
    for sizes in [vec![1], vec![4, 1, 9, 2], vec![6, 4, 8, 4], vec![17, 3]] {
        let (mut caller, mut callee) = memory_pipe(64);
        let mut rest = &bytes[..];
        let mut i = 0;
        while !rest.is_empty() {
            let n = sizes[i % sizes.len()].min(rest.len());
            block_on(caller.send(&rest[..n])).unwrap();
            rest = &rest[n..];
            i += 1;
        }
        let echo = Echo::answering(b"ok");
        let served = block_on(serve_pipe(&mut callee, A, &*echo)).unwrap();
        assert_eq!(served, Served::Answered);
        assert_eq!(echo.calls()[0].1, b"the cert");
        assert_eq!(echo.calls()[0].2, pattern(300, 5));
        assert_eq!(drain(&mut caller), b"\0\0\0\x02ok");
    }
}

#[test]
fn the_answerer_is_told_who_the_link_says_is_calling() {
    let net = MemoryPipeNet::new(20);
    let echo = Echo::answering(b"hi");
    net.listen(B, echo.clone());
    // A's cert could claim anything; the answerer still gets A's endpoint.
    block_on(
        net.transport(A)
            .request(&addr(B), b"I am C".to_vec(), b"q".to_vec()),
    )
    .unwrap();
    assert_eq!(echo.calls()[0].0, A);
}

#[test]
fn no_answer_closes_the_pipe_and_the_caller_sees_it_broken() {
    let net = MemoryPipeNet::new(20);
    let echo = Arc::new(Echo::default());
    net.listen(B, echo.clone());
    let err = block_on(
        net.transport(A)
            .request(&addr(B), b"c".to_vec(), b"r".to_vec()),
    );
    assert!(matches!(err, Err(TransportError::Broken(_))), "{err:?}");
    assert_eq!(echo.calls().len(), 1);
}

#[test]
fn a_phone_out_of_range_is_unreachable() {
    let net = MemoryPipeNet::new(20);
    let echo = Echo::answering(b"hi");
    net.listen(B, echo.clone());
    net.leave(B);
    let err = block_on(
        net.transport(A)
            .request(&addr(B), b"c".to_vec(), b"r".to_vec()),
    );
    assert!(
        matches!(err, Err(TransportError::Unreachable(_))),
        "{err:?}"
    );
    assert!(echo.calls().is_empty());
}

#[test]
fn garbage_is_refused_before_anything_else_is_read() {
    for garbage in [
        &b"GET / HTTP/1.1\r\n\r\n"[..],
        b"firl/2\0\0\0\x01x\0\0\0\x01y",
        b"\0\0\0\x01x\0\0\0\x01y",
        b"FIRL/1",
    ] {
        let (mut caller, mut callee) = memory_pipe(4);
        for c in garbage.chunks(4) {
            block_on(caller.send(c)).unwrap();
        }
        // Not closed: the answerer must refuse without waiting for more.
        let echo = Echo::answering(b"never");
        let refused = block_on(serve_pipe(&mut callee, A, &*echo));
        assert_eq!(refused, Err(FrameError::NotFirl), "{garbage:?}");
        assert!(echo.calls().is_empty());
        assert!(drain(&mut caller).is_empty(), "closed, unanswered");
    }
}

#[test]
fn an_oversize_frame_is_refused_from_its_length_alone() {
    for which in 0..2 {
        let (mut caller, mut callee) = memory_pipe(32);
        let mut bytes = PIPE_PREAMBLE.to_vec();
        if which == 1 {
            bytes.extend(encode(&[], &[b"cert"]).unwrap());
        }
        bytes.extend(((MAX_FRAME + 1) as u32).to_be_bytes());
        bytes.extend(b"and a little");
        block_on(caller.send(&bytes)).unwrap();
        let echo = Echo::answering(b"never");
        let refused = block_on(serve_pipe(&mut callee, A, &*echo));
        assert_eq!(refused, Err(FrameError::TooLarge(MAX_FRAME + 1)));
        assert!(echo.calls().is_empty());
        assert!(drain(&mut caller).is_empty());
    }
    // Even the largest length there is.
    let (mut caller, mut callee) = memory_pipe(32);
    let mut bytes = PIPE_PREAMBLE.to_vec();
    bytes.extend(u32::MAX.to_be_bytes());
    block_on(caller.send(&bytes)).unwrap();
    let refused = block_on(serve_pipe(&mut callee, A, &*Echo::answering(b"x")));
    assert_eq!(refused, Err(FrameError::TooLarge(u32::MAX as usize)));
}

#[test]
fn an_oversize_answer_is_refused_by_the_caller() {
    let (mut caller, mut callee) = memory_pipe(32);
    let mut bytes = ((MAX_FRAME + 1) as u32).to_be_bytes().to_vec();
    bytes.extend(b"whatever");
    block_on(callee.send(&bytes)).unwrap();
    let err = block_on(exchange(&mut caller, b"c", b"r"));
    assert!(matches!(err, Err(TransportError::Broken(_))), "{err:?}");
}

#[test]
fn oversize_frames_are_never_sent() {
    let net = MemoryPipeNet::new(512);
    let echo = Echo::answering(b"x");
    net.listen(B, echo.clone());
    let t = net.transport(A);
    for (cert, request) in [
        (vec![0; MAX_FRAME + 1], vec![]),
        (vec![], vec![0; MAX_FRAME + 1]),
    ] {
        let err = block_on(t.request(&addr(B), cert, request));
        assert!(matches!(err, Err(TransportError::Broken(_))));
    }
    assert!(echo.calls().is_empty());
    // An answer too large to send isn't sent: the pipe just closes.
    let (mut caller, mut callee) = memory_pipe(512);
    block_on(caller.send(&encode(PIPE_PREAMBLE, &[b"c", b"r"]).unwrap())).unwrap();
    let huge = Echo::answering(&vec![0; MAX_FRAME + 1]);
    let served = block_on(serve_pipe(&mut callee, A, &*huge));
    assert_eq!(served, Err(FrameError::TooLarge(MAX_FRAME + 1)));
    assert!(drain(&mut caller).is_empty());
}

#[test]
fn a_pipe_closed_mid_message_is_refused_unanswered() {
    let whole = encode(PIPE_PREAMBLE, &[b"the cert", b"the request"]).unwrap();
    // Cut everywhere: in the preamble, in a length, in a frame, between.
    for cut in 0..whole.len() {
        let (mut caller, mut callee) = memory_pipe(7);
        for c in whole[..cut].chunks(7) {
            block_on(caller.send(c)).unwrap();
        }
        caller.close();
        let echo = Echo::answering(b"never");
        let refused = block_on(serve_pipe(&mut callee, A, &*echo));
        assert_eq!(refused, Err(FrameError::Ended), "cut at {cut}");
        assert!(echo.calls().is_empty(), "cut at {cut}");
    }
}

#[test]
fn an_answer_cut_short_is_a_broken_exchange() {
    let whole = encode(&[], &[b"the answer"]).unwrap();
    let asked = encode(PIPE_PREAMBLE, &[b"c", b"r"]).unwrap().len();
    for cut in 0..whole.len() {
        let (mut caller, mut callee) = memory_pipe(3);
        let part = whole[..cut].to_vec();
        let answerer = std::thread::spawn(move || {
            block_on(Reader::new().exact(&mut callee, asked)).unwrap();
            for c in part.chunks(3) {
                block_on(callee.send(c)).unwrap();
            }
            callee.close();
        });
        let err = block_on(exchange(&mut caller, b"c", b"r"));
        assert!(
            matches!(err, Err(TransportError::Broken(_))),
            "cut at {cut}"
        );
        answerer.join().unwrap();
    }
}

#[test]
fn the_memory_pipe_refuses_chunks_over_its_mtu() {
    let (mut a, _b) = memory_pipe(20);
    assert_eq!(
        block_on(a.send(&[0; 21])),
        Err(PipeError::ChunkTooLarge { len: 21, mtu: 20 })
    );
    assert_eq!(memory_pipe(0).0.mtu(), 1, "an MTU is at least 1");
}

#[test]
fn caller_and_answerer_on_two_threads_wake_each_other() {
    let (mut caller, mut callee) = memory_pipe(20);
    let echo = Echo::answering(&pattern(5000, 8));
    let served = {
        let echo = echo.clone();
        std::thread::spawn(move || block_on(serve_pipe(&mut callee, B, &*echo)))
    };
    let answer = block_on(exchange(&mut caller, &pattern(100, 6), &pattern(2000, 7))).unwrap();
    assert_eq!(answer, pattern(5000, 8));
    assert_eq!(served.join().unwrap(), Ok(Served::Answered));
    assert_eq!(echo.calls()[0].2, pattern(2000, 7));
}

#[test]
fn every_exchange_uses_a_fresh_pipe() {
    let net = MemoryPipeNet::new(20);
    let count = Arc::new(AtomicUsize::new(0));
    struct Count(Arc<AtomicUsize>);
    impl Inbound for Count {
        fn answer(&self, _: [u8; 32], _: &[u8], request: &[u8]) -> Option<Vec<u8>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Some(request.to_vec())
        }
    }
    net.listen(B, Arc::new(Count(count.clone())));
    let t = net.transport(A);
    for i in 0..5u8 {
        let got = block_on(t.request(&addr(B), vec![], vec![i; 30])).unwrap();
        assert_eq!(got, vec![i; 30]);
    }
    assert_eq!(count.load(Ordering::SeqCst), 5);
}

#[test]
fn errors_display() {
    for e in [
        FrameError::NotFirl,
        FrameError::TooLarge(9),
        FrameError::Ended,
        FrameError::Pipe(PipeError::Link("off".into())),
        FrameError::Pipe(PipeError::ChunkTooLarge { len: 2, mtu: 1 }),
        FrameError::from(PipeError::Closed),
    ] {
        assert!(!e.to_string().is_empty());
    }
    assert_eq!(FrameError::from(PipeError::Closed), FrameError::Ended);
    assert!(!PipeError::Closed.to_string().is_empty());
}
