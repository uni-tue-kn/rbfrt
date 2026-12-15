use super::*;
use crate::bfrt::Convert;
use crate::table::{ActionData, ToBytes};
use bfrt_proto::{entity::Entity, key_field::MatchType, table_entry::Value};
use std::net::{Ipv4Addr, Ipv6Addr};

#[test]
fn integer_network_order() {
    assert_eq!((-2i8).to_bytes(), [254]);
    assert_eq!((-2i16).to_bytes(), [255, 254]);
    assert_eq!((-2i32).to_bytes(), [255, 255, 255, 254]);
    assert_eq!(0x1234u16.to_bytes(), [0x12, 0x34]);
    for n in [0u32, 1, 255, 256, 65535, 65536, u32::MAX] {
        assert_eq!(n.to_bytes(), n.to_be_bytes());
        assert_eq!(n.to_bytes().to_u32(), n);
        assert_eq!(ActionData::new("x", n).as_u64(), u64::from(n));
    }
    for bit in 0..128 {
        let n = 1u128 << bit;
        assert_eq!(ActionData::new("x", n).as_u128(), n);
        if bit < 64 {
            assert_eq!((n as u64).to_bytes().to_u64(), n as u64);
        }
    }
}

#[test]
fn byte_padding_and_overflow() {
    for width in [1u32, 7, 8, 9, 16, 24, 32, 48, 64, 128] {
        let size = width.div_ceil(8) as usize;
        assert_eq!(vec![0; 20].convert("x", width).unwrap(), vec![0; size]);
        let max = u128::MAX >> (128 - width);
        assert_eq!(
            max.to_bytes().convert("x", width).unwrap(),
            max.to_be_bytes()[16 - size..]
        );
        assert!(
            matches!(vec![1;size+1].convert("x",width), Err(RBFRTError::ConvertError{width:w,..}) if w==width)
        );
    }
    assert_eq!(vec![0, 65].convert("s", u32::MAX).unwrap(), [0, 65]);
}

#[test]
fn ip_addresses_and_invalid_lengths() {
    for addr in [
        Ipv4Addr::LOCALHOST,
        Ipv4Addr::BROADCAST,
        Ipv4Addr::new(192, 0, 2, 1),
    ] {
        assert_eq!(addr.to_bytes(), addr.octets());
        assert_eq!(addr.to_bytes().to_ipv4().unwrap(), addr);
    }
    for addr in [
        Ipv6Addr::LOCALHOST,
        Ipv6Addr::from(u128::MAX),
        "2001:db8::1".parse().unwrap(),
    ] {
        assert_eq!(addr.to_bytes(), addr.octets());
        assert_eq!(addr.to_bytes().to_ipv6().unwrap(), addr);
    }
    for len in 0..=17 {
        assert_eq!(vec![0u8; len].to_ipv4().is_ok(), len == 4);
        assert_eq!(vec![0u8; len].to_ipv6().is_ok(), len == 16);
    }
}

#[test]
fn arrays_strings_and_flags() {
    assert_eq!(vec![1u8, 2, 3, 4, 5, 6].to_int_arr(), [0x01020304, 0x0506]);
    assert!(Vec::<u8>::new().to_int_arr().is_empty());
    assert_eq!("port/ä".to_bytes().to_string(), "port/ä");
    for flag in [true, false] {
        assert_eq!(flag.to_bytes(), [u8::from(flag)]);
        assert_eq!(flag.to_bytes().to_bool(), flag);
    }
    let req = Request::new(TABLE).action_data_repeated("ports", vec![1u16, 256]);
    assert_eq!(
        req.get_action_data_repeated()[0].get_data(),
        &[vec![0, 1], vec![1, 0]]
    );
}

fn schema() -> BFRTInfo {
    serde_json::from_slice(SCHEMA).unwrap()
}

#[test]
fn metadata_names_and_ids() {
    let info = schema();
    let t = info.table_get_by_id(34015989).unwrap();
    assert_eq!(t.name(), "pipe.ingress.exact_forward");
    assert_eq!(info.table_get(TABLE).unwrap().name(), t.name());
    assert!(info.table_get(t.name()).is_ok());
    assert!(matches!(
        info.table_get("exact_forward"),
        Err(RBFRTError::UnknownTable { .. })
    ));
    assert!(matches!(
        info.table_get_by_id(0),
        Err(RBFRTError::UnknownTableId { .. })
    ));
    assert!(matches!(
        info.learn_filter_get(0),
        Err(RBFRTError::UnknownLearnFilter { .. })
    ));
    let filter = info.learn_filter_get(2385927180).unwrap();
    assert_eq!(filter.get_data_field_name_by_id(1).unwrap(), "value");
    assert!(matches!(
        filter.get_data_field_name_by_id(2),
        Err(RBFRTError::UnknownLearnFilterField { .. })
    ));
}

#[test]
fn read_and_default_entry_flags() {
    let info = schema();
    let t = info.table_get(TABLE).unwrap();
    for default in [true, false] {
        let req = Request::new(TABLE).default(default).pipe(2);
        let Entity::TableEntry(read) = t
            .build_read_request(&req, &TargetDevice::default())
            .unwrap()
            .entity
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(read.is_default_entry, default);
        assert_eq!(read.entry_tgt.unwrap().pipe_id, 2);
        assert!(read.data.is_none() && read.value.is_none());
        let update = t
            .build_write_request(
                &req.action("ingress.drop").request_type(RequestType::Update),
                &TargetDevice::default(),
            )
            .unwrap();
        assert_eq!(update.r#type, 2);
        let Entity::TableEntry(write) = update.entity.unwrap().entity.unwrap() else {
            panic!()
        };
        assert_eq!(write.is_default_entry, default);
        assert_eq!(write.data.unwrap().action_id, 33281717);
    }
}

#[test]
fn exact_write_wire_format_and_decode() {
    let info = schema();
    let t = info.table_get(TABLE).unwrap();
    let req = Request::new(TABLE)
        .match_key(KEY, MatchValue::exact(0x1234u16))
        .action("ingress.do_forward")
        .action_data("e_port", 511);
    let insert = t
        .build_write_request(&req, &TargetDevice::default())
        .unwrap();
    assert_eq!(insert.r#type, 1);
    let entity = insert.entity.unwrap().entity.unwrap();
    let Entity::TableEntry(ref entry) = entity else {
        panic!()
    };
    assert_eq!(entry.table_id, 34015989);
    let Some(Value::Key(key)) = &entry.value else {
        panic!()
    };
    assert_eq!(key.fields[0].field_id, 1);
    let Some(MatchType::Exact(exact)) = &key.fields[0].match_type else {
        panic!()
    };
    assert_eq!(exact.value, [0, 0, 0x12, 0x34]);
    let data = entry.data.as_ref().unwrap();
    assert_eq!(data.action_id, 30696436);
    assert_eq!(
        data.fields[0].value,
        Some(bfrt_proto::data_field::Value::Stream(vec![1, 255]))
    );
    let parsed = t.parse_read_request(entity, TABLE).unwrap();
    assert_eq!(parsed.get_action_data("e_port").unwrap().as_u32(), 511);
    assert_eq!(
        parsed.get_key(KEY).unwrap().get_exact_value().to_u32(),
        0x1234
    );
    let delete = t
        .build_delete_request(&req, &TargetDevice::default())
        .unwrap();
    let Entity::TableEntry(entry) = delete.entity.unwrap().entity.unwrap() else {
        panic!()
    };
    assert!(entry.data.is_none() && entry.value.is_some());
}

#[test]
fn invalid_fields_are_rejected() {
    let info = schema();
    let t = info.table_get(TABLE).unwrap();
    let target = TargetDevice::default();
    let req = Request::new(TABLE);
    assert!(matches!(
        t.build_read_request(
            &req.clone().match_key("missing", MatchValue::exact(1)),
            &target
        ),
        Err(RBFRTError::UnknownKeyName { .. })
    ));
    assert!(matches!(
        t.build_write_request(
            &req.clone().action("missing").action_data("e_port", 1),
            &target
        ),
        Err(RBFRTError::UnknownActionName { .. })
    ));
    let forward = req.action("ingress.do_forward");
    assert!(matches!(
        t.build_write_request(&forward.clone().action_data("missing", 1), &target),
        Err(RBFRTError::UnknownActionDataName { .. })
    ));
    assert!(matches!(
        t.build_write_request(&forward.action_data("e_port", 65536), &target),
        Err(RBFRTError::ConvertError { .. })
    ));
}

#[test]
fn register_preserves_multiple_pipes_and_fields() {
    let entry = TableEntry {
        table_id: 1,
        table_name: "r".into(),
        action: "NoAction".into(),
        default_entry: false,
        match_keys: HashMap::from([("$REGISTER_INDEX".into(), MatchValue::exact(42))]),
        action_data: vec![
            ActionData::new("a", 1u8),
            ActionData::new("b", 255u8),
            ActionData::new("a", 2u8),
        ],
    };
    let reg = register::Register::parse_register_entries(vec![entry], "r");
    assert_eq!(reg.name(), "r");
    assert!(reg.get(0).is_none());
    let row = reg.get(42).unwrap();
    assert_eq!(row.get_index(), 42);
    assert_eq!(row.get("a").unwrap(), &[vec![1], vec![2]]);
    assert_eq!(row.get("b").unwrap(), &[vec![255]]);
    assert!(row.get("c").is_none());
}

#[test]
fn operation_wire_names() {
    use table::TableOperation;
    let info = schema();
    let t = info.table_get(TABLE).unwrap();
    for (operation, name) in [
        (TableOperation::SyncRegister, "SyncRegisters"),
        (TableOperation::SyncCounters, "SyncCounters"),
    ] {
        let req = Request::new(TABLE).operation(operation);
        let update = t.build_operation_request(&req).unwrap();
        let Entity::TableOperation(op) = update.entity.unwrap().entity.unwrap() else {
            panic!()
        };
        assert_eq!(op.table_id, 34015989);
        assert_eq!(op.table_operations_type, name);
    }
}

#[test]
fn rejects_partial_byte_overflow() {
    for width in 1..128 {
        let overflow = (1u128 << width).to_bytes();
        assert!(
            matches!(overflow.convert("field",width), Err(RBFRTError::ConvertError{width:w,..}) if w==width)
        );
    }
    let info = schema();
    let req = Request::new(TABLE)
        .action("ingress.do_forward")
        .action_data("e_port", 512);
    assert!(matches!(
        info.table_get(TABLE)
            .unwrap()
            .build_write_request(&req, &TargetDevice::default()),
        Err(RBFRTError::ConvertError { width: 9, .. })
    ));
}

#[test]
fn unknown_parameterless_action() {
    let info = schema();
    let req = Request::new(TABLE).action("missing");
    assert!(
        matches!(info.table_get(TABLE).unwrap().build_write_request(&req,&TargetDevice::default()),Err(RBFRTError::UnknownActionName{name}) if name=="missing")
    );
}

#[test]
fn incomplete_field_metadata() {
    for ty in [
        serde_json::Value::Null,
        serde_json::json!({"type":"bytes"}),
        serde_json::json!({"type":"unknown"}),
    ] {
        let mut metadata: serde_json::Value = serde_json::from_slice(SCHEMA).unwrap();
        metadata["tables"][0]["action_specs"][0]["data"][0]["type"] = ty;
        let info: BFRTInfo = serde_json::from_value(metadata).unwrap();
        let req = Request::new(TABLE)
            .action("ingress.do_forward")
            .action_data("e_port", 1);
        let result = info
            .table_get(TABLE)
            .unwrap()
            .build_write_request(&req, &TargetDevice::default());
        assert!(matches!(result, Err(RBFRTError::GenericError { .. })));
    }
}

#[test]
fn repeated_field_widths() {
    let info = schema();
    let table = info.table_get(TABLE).unwrap();
    let write = |values: Vec<u32>| {
        let req = Request::new(TABLE)
            .action("ingress.do_forward")
            .action_data_repeated("e_port", values);
        table.build_write_request(&req, &TargetDevice::default())
    };
    assert!(write(vec![511]).is_ok());
    assert!(matches!(
        write(vec![512]),
        Err(RBFRTError::ConvertError { width: 9, .. })
    ));
    assert!(matches!(
        write(vec![]),
        Err(RBFRTError::GenericError { .. })
    ));
}

#[test]
fn incomplete_key_or_data_field() {
    let info = schema();
    let table = info.table_get(TABLE).unwrap();
    let req = Request::new(TABLE)
        .match_key(KEY, MatchValue::exact(1))
        .action("ingress.do_forward")
        .action_data("e_port", 1);
    let insert = table
        .build_write_request(&req, &TargetDevice::default())
        .unwrap();
    let Entity::TableEntry(mut entry) = insert.entity.unwrap().entity.unwrap() else {
        panic!()
    };
    let mut missing_value = entry.clone();
    missing_value.data.as_mut().unwrap().fields[0].value = None;
    let Some(Value::Key(key)) = &mut entry.value else {
        panic!()
    };
    key.fields[0].match_type = None;
    for malformed in [entry, missing_value] {
        assert!(matches!(
            table.parse_read_request(Entity::TableEntry(malformed), TABLE),
            Err(RBFRTError::UnknownReadResult {})
        ));
    }
}

#[test]
fn packet_buffer_preserves_every_byte() {
    let info = schema();
    let name = "tf1.pktgen.pkt_buffer";
    let table = info.table_get(name).unwrap();
    for payload in [vec![0xbb, 2, 0, 0], vec![0, 0, 0xff, 0], vec![0; 64]] {
        let req = Request::new(name)
            .match_key("pkt_buffer_offset", MatchValue::exact(0u32))
            .match_key("pkt_buffer_size", MatchValue::exact(payload.len() as u32))
            .action_data_repeated("buffer", vec![payload.clone()])
            .request_type(RequestType::Update);
        let update = table
            .build_write_request(&req, &TargetDevice::default())
            .unwrap();
        let Entity::TableEntry(entry) = update.entity.unwrap().entity.unwrap() else {
            panic!()
        };
        let data = entry.data.unwrap();
        assert_eq!(
            data.fields[0].value,
            Some(bfrt_proto::data_field::Value::Stream(payload))
        );
    }
}
