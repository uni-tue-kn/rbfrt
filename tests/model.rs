//! Run only against the disposable model created by tests/ci/run-model.sh.
use rbfrt::error::RBFRTError;
use rbfrt::table::{MatchValue, Request, ToBytes};
use rbfrt::util::{Port, PortManager, Speed, FEC};
use rbfrt::{register, SwitchConnection};

type Result = std::result::Result<(), Box<dyn std::error::Error>>;
const EXACT: &str = "ingress.exact_forward";
const KEY: &str = "hdr.test.value";
const REG: &str = "ingress.packets";
const FIELD: &str = "ingress.packets.f1";

async fn connect(id: u32) -> SwitchConnection {
    let port = std::env::var("RBFRT_TEST_PORT").unwrap().parse().unwrap();
    SwitchConnection::builder("127.0.0.1", port)
        .device_id(0)
        .client_id(id)
        .p4_name("rbfrt_test")
        .connect()
        .await
        .unwrap()
}

fn forward(key: Request, port: u32) -> Request {
    key.action("ingress.do_forward").action_data("e_port", port)
}

async fn lifecycle(id: u32, key: Request) -> Result {
    let switch = connect(id).await;
    let table = key.get_table_name();
    assert!(switch.has_table(table));
    switch.write_table_entry(forward(key.clone(), 20)).await?;
    let entries = switch.get_table_entries(key.clone()).await?;
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.get_action_name(), "ingress.do_forward");
    assert_eq!(entry.get_action_data("e_port")?.as_u32(), 20);
    assert!(!entry.default_entry);
    for (name, value) in key.get_match_keys() {
        let actual = entry.get_key(name)?;
        match (value, actual) {
            (MatchValue::ExactValue { bytes: a }, MatchValue::ExactValue { bytes: b }) => {
                assert_eq!(a.to_u32(), b.to_u32())
            }
            (MatchValue::RangeValue { .. }, MatchValue::RangeValue { .. }) => {
                assert_eq!(value.get_range_value(), actual.get_range_value())
            }
            (
                MatchValue::LPM {
                    bytes: a,
                    prefix_length: x,
                },
                MatchValue::LPM {
                    bytes: b,
                    prefix_length: y,
                },
            ) => assert_eq!((a, x), (b, y)),
            (
                MatchValue::Ternary { value: a, mask: x },
                MatchValue::Ternary { value: b, mask: y },
            ) => assert_eq!((a, x), (b, y)),
            _ => panic!("unexpected key {actual:?}"),
        }
    }
    let all = switch.get_table_entries(Request::new(table)).await?;
    assert_eq!(all.iter().filter(|e| !e.default_entry).count(), 1);
    assert!(all
        .iter()
        .any(|e| e.default_entry && e.action == "ingress.drop"));
    switch
        .update_table_entry(key.clone().action("ingress.drop"))
        .await?;
    let updated = switch.get_table_entries(key.clone()).await?;
    assert_eq!(updated[0].get_action_name(), "ingress.drop");
    switch.delete_table_entry(key.clone()).await?;
    assert!(switch.get_table_entries(key).await?.is_empty());
    Ok(())
}

#[tokio::test]
#[ignore]
async fn exact() -> Result {
    lifecycle(1, Request::new(EXACT).match_key(KEY, MatchValue::exact(10))).await
}
#[tokio::test]
#[ignore]
async fn lpm() -> Result {
    lifecycle(
        2,
        Request::new("ingress.lpm_forward").match_key(KEY, MatchValue::lpm(0xc0000200u32, 24)),
    )
    .await
}
#[tokio::test]
#[ignore]
async fn ternary() -> Result {
    lifecycle(
        3,
        Request::new("ingress.ternary_forward")
            .match_key(KEY, MatchValue::ternary(0xab00u32, 0xff00))
            .match_key("$MATCH_PRIORITY", MatchValue::exact(1)),
    )
    .await
}
#[tokio::test]
#[ignore]
async fn range() -> Result {
    lifecycle(
        4,
        Request::new("ingress.range_forward")
            .match_key("value", MatchValue::range(10u16, 30))
            .match_key("$MATCH_PRIORITY", MatchValue::exact(1)),
    )
    .await
}

#[tokio::test]
#[ignore]
async fn batch_and_recovery() -> Result {
    let switch = connect(5).await;
    let keys: Vec<_> = (0..256)
        .map(|k| Request::new(EXACT).match_key(KEY, MatchValue::exact(k)))
        .collect();
    let writes: Vec<_> = keys.iter().cloned().map(|k| forward(k, 12)).collect();
    switch.write_table_entries(writes.clone()).await?;
    assert!(matches!(
        switch.write_table_entries(writes).await,
        Err(RBFRTError::GRPCError { .. })
    ));
    switch
        .update_table_entries(keys.iter().cloned().map(|k| forward(k, 24)).collect())
        .await?;
    let entries = switch.get_tables_entries(keys.clone()).await?;
    assert_eq!(entries.len(), keys.len());
    for e in entries {
        assert_eq!(e.get_action_data("e_port")?.as_u32(), 24);
    }
    switch.delete_table_entries(keys[..128].to_vec()).await?;
    let remaining = switch.get_table_entries(Request::new(EXACT)).await?;
    assert_eq!(remaining.iter().filter(|e| !e.default_entry).count(), 128);
    switch.clear_table(EXACT).await?;
    assert!(switch
        .get_table_entries(Request::new(EXACT))
        .await?
        .iter()
        .all(|e| e.default_entry));
    Ok(())
}

#[tokio::test]
#[ignore]
async fn registers() -> Result {
    let switch = connect(6).await;
    let indices = [0, 5, 4095];
    let keys = indices.map(|i| register::Request::new(REG).index(i));
    switch
        .write_register_entries(
            indices
                .map(|i| register::Request::new(REG).index(i).data(FIELD, i + 20))
                .to_vec(),
        )
        .await?;
    let values = switch.get_register_entries(keys.to_vec()).await?;
    assert_eq!(values.entries().len(), 3);
    for i in indices {
        assert_eq!(
            values.get(i).unwrap().get(FIELD).unwrap()[0].to_u32(),
            i + 20
        );
    }
    switch
        .write_register_entry(register::Request::new(REG).index(5).data(FIELD, 42))
        .await?;
    let result = switch
        .get_register_entry(register::Request::new(REG).index(5))
        .await?;
    assert_eq!(result.get(5).unwrap().get(FIELD).unwrap()[0].to_u32(), 42);
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn ports_and_forwarding() -> Result {
    let switch = connect(7).await;
    let pm = PortManager::new(&switch).await;
    // The supervisor preconfigures 10G ports on the disposable model.
    pm.clear_ports(&switch).await?;
    let (speed, fec) = if std::env::var("RBFRT_TARGET")? == "tofino" {
        (Speed::BF_SPEED_25G, FEC::BF_FEC_TYP_NONE)
    } else {
        (Speed::BF_SPEED_100G, FEC::BF_FEC_TYP_REED_SOLOMON)
    };
    for front in [1, 2] {
        let dev = pm.dev_port(front, 0)?;
        assert_eq!(pm.frontpanel_port(dev)?, (front, 0));
        let port = Port::new(front, 0)
            .speed(speed.clone())
            .fec(fec.clone())
            .enable();
        pm.add_port(&switch, &port).await?;
        let ports = pm.get_ports(&switch).await?;
        let found = ports
            .iter()
            .find(|p| p.get_dev_port() == Some(dev))
            .unwrap();
        assert_eq!(found.get_speed(), &speed);
        assert_eq!(found.get_fec(), &fec);
    }
    let out = pm.dev_port(2, 0)?;
    let exact = Request::new(EXACT).match_key(KEY, MatchValue::exact(1234));
    let route = |prefix| {
        Request::new("ingress.lpm_forward").match_key(KEY, MatchValue::lpm(0x0a000000u32, prefix))
    };
    switch
        .write_table_entries(vec![
            forward(exact, out),
            forward(route(8), out),
            route(16).action("ingress.drop"),
        ])
        .await?;
    packet(0x88b5, 1234, true)?;
    let digest = switch
        .digest_queue
        .recv_timeout(std::time::Duration::from_secs(5))?;
    assert_eq!(digest.name, "pipe.IngressDeparser.event");
    assert_eq!(digest.data["value"].to_u32(), 1234);
    packet(0x88b5, 1235, false)?;
    packet(0x88b6, 0x0a000001, false)?;
    packet(0x88b6, 0x0a010001, true)?;
    switch.delete_table_entry(route(16)).await?;
    packet(0x88b6, 0x0a000001, true)?;
    let ternary = Request::new("ingress.ternary_forward")
        .match_key(KEY, MatchValue::ternary(0xab00u32, 0xff00))
        .match_key("$MATCH_PRIORITY", MatchValue::exact(1));
    let range = Request::new("ingress.range_forward")
        .match_key("value", MatchValue::range(10u16, 30))
        .match_key("$MATCH_PRIORITY", MatchValue::exact(1));
    switch
        .write_table_entries(vec![forward(ternary, out), forward(range, out)])
        .await?;
    packet(0x88b7, 0xab42, true)?;
    packet(0x88b7, 0xac42, false)?;
    for (value, expected) in [(9, false), (10, true), (30, true), (31, false)] {
        packet(0x88b8, value, expected)?;
    }
    switch
        .clear_tables(vec![
            EXACT,
            "ingress.lpm_forward",
            "ingress.ternary_forward",
            "ingress.range_forward",
        ])
        .await?;
    for front in [1, 2] {
        let dev = pm.dev_port(front, 0)?;
        pm.delete_port(&switch, &Port::new(front, 0)).await?;
        assert!(pm
            .get_ports(&switch)
            .await?
            .iter()
            .all(|p| p.get_dev_port() != Some(dev)));
    }
    Ok(())
}

fn packet(kind: u16, value: u32, expected: bool) -> Result {
    let status = std::process::Command::new("docker")
        .args([
            "exec",
            &std::env::var("RBFRT_CONTAINER")?,
            "python3",
            "-c",
            include_str!("ci/packet.py"),
            &format!("{kind}"),
            &format!("{value}"),
            if expected { "1" } else { "0" },
        ])
        .status()?;
    assert!(status.success(), "packet verification failed");
    Ok(())
}

#[tokio::test]
#[ignore]
async fn packet_generator_buffer() -> Result {
    let switch = connect(8).await;
    let table = match std::env::var("RBFRT_TARGET")?.as_str() {
        "tofino" => "tf1.pktgen.pkt_buffer",
        "tofino2" => "tf2.pktgen.pkt_buffer",
        _ => panic!("unknown model target"),
    };
    // Match P4TG's batched updates with one packed byte vector per packet.
    let mut packet = vec![0u8; 64];
    packet[..2].copy_from_slice(&[0xbb, 2]);
    let mut leading_zeros = vec![0u8; 64];
    leading_zeros[63] = 0xff;
    let packets = [packet, leading_zeros];
    let key = |i: usize| {
        Request::new(table)
            .match_key("pkt_buffer_offset", MatchValue::exact((i * 64) as u32))
            .match_key("pkt_buffer_size", MatchValue::exact(64u32))
    };
    let updates = packets
        .iter()
        .enumerate()
        .map(|(i, packet)| key(i).action_data_repeated("buffer", vec![packet.clone()]))
        .collect();
    switch.update_table_entries(updates).await?;
    for (i, packet) in packets.iter().enumerate() {
        let entries = switch.get_table_entries(key(i).pipe(0)).await?;
        assert_eq!(entries.len(), 1);
        // BF Runtime returns the buffer as an IntArray with one u32 per octet.
        let actual = entries[0]
            .get_action_data("buffer")?
            .get_data()
            .to_int_arr();
        let expected: Vec<_> = packet.iter().copied().map(u32::from).collect();
        assert_eq!(actual, expected);
    }
    Ok(())
}
