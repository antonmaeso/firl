//! `MemoryDirectory` passes the `Directory` contract.

use firl_ports::directory_contract::check_directory;
use firl_ports::MemoryDirectory;

fn block_on<F: std::future::Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
    }
}

#[test]
fn memory_directory_meets_the_contract() {
    block_on(check_directory(&MemoryDirectory::new(), 0));
}
