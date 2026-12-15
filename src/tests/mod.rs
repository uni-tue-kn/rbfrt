use super::*;

/// Observe the actual number of BF Runtime messages independently of the
/// public reader. Always finish the RPC before sending another one.
#[tokio::test]
#[ignore = "requires tests/ci/run-model.sh"]
async fn model_read_stream() -> Result<(), Box<dyn std::error::Error>> {
    let port = std::env::var("RBFRT_TEST_PORT")?.parse()?;
    let switch = SwitchConnection::builder("127.0.0.1", port)
        .client_id(17)
        .device_id(0)
        .p4_name("rbfrt_test")
        .connect()
        .await?;
    let register = Request::new("ingress.packets");
    for count in [1, 2, 8] {
        let requests = vec![register.clone().request_type(RequestType::Read); count];
        let DispatchResult::ReadResult { response } = switch.dispatch_request(&requests).await?
        else {
            unreachable!()
        };
        let mut stream = response.into_inner();
        let mut sizes = vec![];
        while let Some(message) = stream.message().await? {
            sizes.push(message.entities.len());
        }
        stream.trailers().await?;
        eprintln!("{count} register scans: entities per ReadResponse = {sizes:?}");
        assert_eq!(sizes.iter().sum::<usize>(), count * 4096);
        for _ in 0..3 {
            let entries = switch.get_tables_entries(requests.clone()).await?;
            assert_eq!(entries.len(), count * 4096);
        }
    }
    Ok(())
}

mod encoding;
const SCHEMA: &[u8] = include_bytes!("schema.json");
const TABLE: &str = "ingress.exact_forward";
const KEY: &str = "hdr.test.value";
mod grpc;

#[cfg(feature = "thrift-support")]
#[test]
fn thrift_routes_calls_to_the_selected_service() {
    use std::io::Read;
    use thrift::protocol::{TMessageIdentifier, TMessageType, TOutputProtocol};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let (_, mut output) =
        thrift_client::connect(&listener.local_addr().unwrap().to_string(), "ts").unwrap();
    let (mut peer, _) = listener.accept().unwrap();
    peer.set_read_timeout(Some(std::time::Duration::from_secs(2)))
        .unwrap();
    output
        .write_message_begin(&TMessageIdentifier::new("probe", TMessageType::Call, 7))
        .unwrap();
    output.write_message_end().unwrap();
    output.flush().unwrap();
    let mut bytes = [0; 20];
    peer.read_exact(&mut bytes).unwrap();
    assert_eq!(
        &bytes,
        b"\x80\x01\x00\x01\x00\x00\x00\x08ts:probe\x00\x00\x00\x07"
    );
}
