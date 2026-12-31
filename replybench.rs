use std::hint::black_box;
use std::time::Instant;

fn main() {
    const JOBS: usize = 100_000;
    let start = Instant::now();
    for i in 0..JOBS {
        let (send, receive) = MAKE_REPLY;
        assert!(matches!(receive.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)));
        let message = black_box([i; 32]);
        DELIVER;
        assert_eq!(black_box(receive.try_recv()).unwrap(), [i; 32]);
        assert!(matches!(receive.try_recv(), Err(std::sync::mpsc::TryRecvError::Disconnected)));
    }
    println!("{} jobs in {} ns", JOBS, start.elapsed().as_nanos());
}
