//! Exercise the real tonic client and generated server on an ephemeral loopback socket.
use super::{RBFRTError, SwitchConnection, SCHEMA, TABLE};
use crate::protos::bfrt_proto::*;
use crate::{register, table};
use bf_runtime_server::{BfRuntime, BfRuntimeServer};
use std::time::Duration;
use tonic::{Request, Response, Status};

type Reply<T> = Result<Response<T>, Status>;
type Replies<T> = tokio_stream::Iter<std::vec::IntoIter<Result<T, Status>>>;

#[derive(Clone, Copy)]
enum Server {
    Normal,
    Reject,
    Close,
    BindError,
    PipelineError,
    ReadError,
    EmptyStream,
    EmptyTable,
    MissingEntity,
    MissingData,
    MissingNonP4,
    InvalidNonP4,
    InvalidP4,
}

#[tonic::async_trait]
impl BfRuntime for Server {
    type ReadStream = Replies<ReadResponse>;
    type StreamChannelStream = Replies<StreamMessageResponse>;

    async fn stream_channel(
        &self,
        request: Request<tonic::Streaming<StreamMessageRequest>>,
    ) -> Reply<Self::StreamChannelStream> {
        let req = request.into_inner().message().await?.unwrap();
        assert_eq!(req.client_id, 42);
        let Some(stream_message_request::Update::Subscribe(sub)) = req.update else {
            panic!()
        };
        assert_eq!(sub.device_id, 7);
        assert!(sub.notifications.unwrap().enable_learn_notifications);
        use stream_message_response::Update::{Digest, Subscribe as Ack};
        let ack = Ack(Subscribe {
            status: Some(crate::protos::google::rpc::Status {
                code: i32::from(matches!(self, Self::Reject)),
                ..Default::default()
            }),
            ..Default::default()
        });
        let digest = Digest(DigestList {
            digest_id: 2385927180,
            data: vec![TableData {
                action_id: 0,
                fields: vec![DataField {
                    field_id: 1,
                    value: Some(data_field::Value::Stream(vec![0, 0, 1, 2])),
                }],
            }],
            ..Default::default()
        });
        let updates = if matches!(self, Self::Close) {
            vec![]
        } else {
            vec![ack, digest]
        };
        let replies: Vec<_> = updates
            .into_iter()
            .map(|u| Ok(StreamMessageResponse { update: Some(u) }))
            .collect();
        Ok(Response::new(tokio_stream::iter(replies)))
    }

    async fn set_forwarding_pipeline_config(
        &self,
        req: Request<SetForwardingPipelineConfigRequest>,
    ) -> Reply<SetForwardingPipelineConfigResponse> {
        let req = req.into_inner();
        assert_eq!((req.device_id, req.client_id), (7, 42));
        assert_eq!(
            req.action,
            set_forwarding_pipeline_config_request::Action::Bind as i32
        );
        if matches!(self, Self::BindError) {
            return Err(Status::permission_denied("bind rejected"));
        }
        Ok(Response::new(Default::default()))
    }

    async fn get_forwarding_pipeline_config(
        &self,
        _: Request<GetForwardingPipelineConfigRequest>,
    ) -> Reply<GetForwardingPipelineConfigResponse> {
        if matches!(self, Self::PipelineError) {
            return Err(Status::unavailable("pipeline unavailable"));
        }
        let mut pipeline = GetForwardingPipelineConfigResponse {
            config: vec![ForwardingPipelineConfig {
                p4_name: "test".into(),
                bfruntime_info: SCHEMA.to_vec(),
                profiles: vec![],
            }],
            non_p4_config: Some(NonP4Config {
                bfruntime_info: br#"{"tables":[]}"#.to_vec(),
            }),
        };
        match self {
            Self::MissingNonP4 => pipeline.non_p4_config = None,
            Self::InvalidNonP4 => pipeline.non_p4_config = Some(NonP4Config::default()),
            Self::InvalidP4 => pipeline.config[0].bfruntime_info = b"{}".to_vec(),
            _ => {}
        }
        Ok(Response::new(pipeline))
    }

    async fn read(&self, req: Request<ReadRequest>) -> Reply<Self::ReadStream> {
        if matches!(self, Self::ReadError) {
            return Err(Status::internal("read failed"));
        }
        let mut req = req.into_inner();
        assert_eq!(req.target.unwrap().device_id, 7);
        assert_eq!(req.client_id, 42);
        assert_eq!(req.p4_name, "test");
        for entity in &mut req.entities {
            let Some(entity::Entity::TableEntry(entry)) = &mut entity.entity else {
                panic!()
            };
            assert_eq!(entry.table_id, 34015989);
            entry.data = Some(TableData {
                action_id: 33281717,
                fields: vec![],
            });
        }
        match self {
            Self::EmptyStream => return Ok(Response::new(tokio_stream::iter(vec![]))),
            Self::EmptyTable => req.entities.clear(),
            Self::MissingEntity => req.entities[0].entity = None,
            Self::MissingData => {
                let Some(entity::Entity::TableEntry(entry)) = &mut req.entities[0].entity else {
                    unreachable!()
                };
                entry.data = None;
            }
            _ => {}
        }
        let response = ReadResponse {
            entities: req.entities,
            status: vec![],
        };
        Ok(Response::new(tokio_stream::iter(vec![Ok(response)])))
    }

    async fn write(&self, req: Request<WriteRequest>) -> Reply<WriteResponse> {
        let req = req.into_inner();
        assert_eq!(req.client_id, 42);
        assert_eq!(req.target.unwrap().device_id, 7);
        if req.updates.len() > 1 {
            // Large per-entry error details must not tear down the connection.
            return Err(Status::with_details(
                tonic::Code::AlreadyExists,
                "duplicate",
                vec![42; 256 * 1024].into(),
            ));
        }
        Ok(Response::new(Default::default()))
    }
}

async fn connect(server: Server, name: &str) -> Result<SwitchConnection, RBFRTError> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let incoming = async_stream::stream! {loop {yield listener.accept().await.map(|p|p.0);}};
    tokio::spawn(
        tonic::transport::Server::builder()
            .add_service(BfRuntimeServer::new(server))
            .serve_with_incoming(incoming),
    );
    tokio::time::timeout(
        Duration::from_secs(5),
        SwitchConnection::builder("127.0.0.1", port)
            .client_id(42)
            .device_id(7)
            .p4_name(name)
            .connect(),
    )
    .await
    .expect("connection timed out")
}

#[tokio::test]
async fn connection_refused() {
    let socket = tokio::net::TcpSocket::new_v4().unwrap();
    socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let port = socket.local_addr().unwrap().port();
    let result = SwitchConnection::builder("127.0.0.1", port)
        .p4_name("test")
        .connect()
        .await;
    assert!(matches!(result,Err(RBFRTError::ConnectionError{port:p,..}) if p==port));
}

#[tokio::test]
async fn subscription_rejected_or_closed() {
    for server in [Server::Reject, Server::Close] {
        assert!(matches!(
            connect(server, "test").await,
            Err(RBFRTError::GenericError { .. })
        ));
    }
}

#[tokio::test]
async fn pipeline_errors() {
    assert!(
        matches!(connect(Server::BindError,"test").await,Err(RBFRTError::GRPCError{message,..}) if message.contains("bind rejected"))
    );
    assert!(matches!(
        connect(Server::PipelineError, "test").await,
        Err(RBFRTError::GetForwardingPipelineError {
            device_id: 7,
            client_id: 42,
            ..
        })
    ));
    assert!(
        matches!(connect(Server::Normal,"absent").await,Err(RBFRTError::P4ProgramError{name}) if name=="absent")
    );
}

#[tokio::test]
async fn notification_and_batched_reads() {
    let switch = connect(Server::Normal, "test").await.unwrap();
    let entries = switch
        .get_tables_entries(vec![table::Request::new(TABLE); 3])
        .await
        .unwrap();
    assert_eq!(entries.len(), 3);
    assert!(entries.iter().all(|e| e.action == "ingress.drop"));
    let digest = tokio::task::spawn_blocking(move || {
        switch.digest_queue.recv_timeout(Duration::from_secs(2))
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(digest.name, "pipe.IngressDeparser.event");
    assert_eq!(digest.data["value"], [0, 0, 1, 2]);
}

#[tokio::test]
async fn large_error_details_and_recovery() {
    let switch = connect(Server::Normal, "test").await.unwrap();
    let req = table::Request::new(TABLE).action("ingress.drop");
    assert!(
        matches!(switch.write_table_entries(vec![req.clone();2]).await,Err(RBFRTError::GRPCError{message,..}) if message=="duplicate")
    );
    switch.write_table_entry(req).await.unwrap();
    assert_eq!(
        switch
            .get_table_entries(table::Request::new(TABLE))
            .await
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn read_failure() {
    let switch = connect(Server::ReadError, "test").await.unwrap();
    assert!(
        matches!(switch.get_table_entries(table::Request::new(TABLE)).await,Err(RBFRTError::GRPCError{message,..}) if message=="read failed")
    );
}

#[tokio::test]
async fn invalid_requests() {
    let switch = connect(Server::Normal, "test").await.unwrap();
    assert!(matches!(
        switch.write_table_entries(vec![]).await,
        Err(RBFRTError::RequestEmpty {})
    ));
    assert!(matches!(
        switch.get_tables_entries(vec![]).await,
        Err(RBFRTError::RequestEmpty {})
    ));
    assert!(matches!(
        switch
            .get_table_entries(table::Request::new("missing"))
            .await,
        Err(RBFRTError::UnknownTable { .. })
    ));
    assert!(matches!(
        switch
            .write_register_entry(register::Request::new("reg"))
            .await,
        Err(RBFRTError::MissingRegisterIndex)
    ));
    assert!(matches!(
        switch
            .get_register_entries(vec![
                register::Request::new("a"),
                register::Request::new("b")
            ])
            .await,
        Err(RBFRTError::GenericError { .. })
    ));
}

#[tokio::test]
async fn missing_program_is_rejected_before_connecting() {
    for builder in [
        SwitchConnection::builder("127.0.0.1", 0),
        SwitchConnection::builder("127.0.0.1", 0).p4_name(""),
    ] {
        assert!(
            matches!(builder.connect().await, Err(RBFRTError::GenericError { message }) if message.contains("P4"))
        );
    }
}

#[tokio::test]
async fn malformed_pipeline_metadata() {
    for server in [
        Server::MissingNonP4,
        Server::InvalidNonP4,
        Server::InvalidP4,
    ] {
        assert!(matches!(
            connect(server, "test").await,
            Err(RBFRTError::GetForwardingPipelineError {
                device_id: 7,
                client_id: 42,
                ..
            })
        ));
    }
}

async fn check_invalid_read(server: Server) {
    let switch = connect(server, "test").await.unwrap();
    let result = switch.get_table_entries(table::Request::new(TABLE)).await;
    assert!(matches!(result, Err(RBFRTError::UnknownReadResult {})));
    tokio::time::timeout(
        Duration::from_secs(3),
        switch.write_table_entry(table::Request::new(TABLE).action("ingress.drop")),
    )
    .await
    .unwrap()
    .unwrap();
}

#[tokio::test]
async fn empty_read_stream() {
    check_invalid_read(Server::EmptyStream).await;
}

#[tokio::test]
async fn incomplete_read_response() {
    check_invalid_read(Server::MissingEntity).await;
    check_invalid_read(Server::MissingData).await;
}

#[tokio::test]
async fn empty_table_is_a_valid_read() {
    let switch = connect(Server::EmptyTable, "test").await.unwrap();
    let entries = switch
        .get_table_entries(table::Request::new(TABLE))
        .await
        .unwrap();
    assert!(entries.is_empty());
}

#[tokio::test]
async fn invalid_local_config_returns_an_error() {
    let mut switch = connect(Server::Normal, "test").await.unwrap();
    for path in ["src/tests/schema.json", "src/tests/nonexistent.conf"] {
        let result = switch.set_forwarding_pipeline(path).await;
        assert!(
            matches!(result, Err(RBFRTError::GenericError { message }) if message.contains(path))
        );
    }
}
