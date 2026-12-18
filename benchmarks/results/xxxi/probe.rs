use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use std::task::{Context, Poll, Waker};
#[test]
fn previous_collector() {
    let mut cx = Context::from_waker(Waker::noop());
    for size in [0, 1, 128, 65_536] {
        let bytes = Bytes::from(vec![7; size]);
        let original = bytes.as_ptr();
        let body = Full::new(bytes);
        let stats = allocation_counter::measure(|| {
            let Poll::Ready(data) =
                std::pin::pin!(async { body.collect().await.unwrap().to_bytes() }).poll(&mut cx)
            else {
                unreachable!();
            };
            assert_eq!(data.len(), size);
            if size != 0 {
                assert_eq!(data.as_ptr(), original);
            }
        });
        println!(
            "size {size}, allocations {}, allocated bytes {}",
            stats.count_total, stats.bytes_total
        );
    }
}
