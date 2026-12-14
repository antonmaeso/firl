//! `MemoryPipe` passes the `BytePipe` contract.

use firl_ports::pipe_contract::check_pipe;
use firl_ports::{memory_pipe, BytePipe};
use std::future::Future;

fn block_on<F: Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
    }
}

#[test]
fn memory_pipe_meets_the_contract() {
    let mut pair = |mtu: usize| {
        let (a, b) = memory_pipe(mtu);
        (
            Box::new(a) as Box<dyn BytePipe>,
            Box::new(b) as Box<dyn BytePipe>,
        )
    };
    block_on(check_pipe(&mut pair));
}
