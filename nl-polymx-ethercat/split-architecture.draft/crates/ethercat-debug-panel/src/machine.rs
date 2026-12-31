//! The machine's server, as this program calls it: any call of `machine.proto` by its name, with
//! the messages as JSON. The JSON is protobuf's own mapping, with the names of the proto file: an
//! enum's value by its name, a 64-bit integer as text, bytes as base64, and an optional field that is
//! not set left out.

use ethercat_grpc::{DESCRIPTOR_SET, VERSION_KEY, version};
use futures_util::{Stream, StreamExt};
use prost_reflect::prost::Message;
use prost_reflect::{
    DescriptorPool, DynamicMessage, MessageDescriptor, MethodDescriptor, SerializeOptions, ServiceDescriptor,
};
use serde_json::Value;
use std::time::Duration;
use tonic::client::Grpc;
use tonic::codec::{Codec, DecodeBuf, Decoder, EncodeBuf, Encoder};
use tonic::codegen::http::uri::PathAndQuery;
use tonic::transport::{Channel, Endpoint};
use tonic::{Request, Status};

/// How long a call that is answered at once may take before the server counts as away.
const ANSWERED_WITHIN: Duration = Duration::from_secs(5);
/// How long a connection may take to come up.
const CONNECTED_WITHIN: Duration = Duration::from_secs(2);

/// One machine's server. Connects when it is first called and again after the server was away.
#[derive(Clone)]
pub struct Machine {
    channel: Channel,
    interface: ServiceDescriptor,
    address: String,
}

impl Machine {
    /// The server at `address`, as `host:port`. Nothing is connected yet.
    pub fn at(address: &str) -> Result<Machine, tonic::transport::Error> {
        let endpoint =
            Endpoint::from_shared(format!("http://{address}"))?.connect_timeout(CONNECTED_WITHIN).tcp_nodelay(true);
        let described = DescriptorPool::decode(DESCRIPTOR_SET).expect("the build wrote it");
        let interface = described.services().next().expect("the proto file has one service");
        Ok(Machine { channel: endpoint.connect_lazy(), interface, address: address.to_owned() })
    }

    pub fn address(&self) -> &str {
        &self.address
    }

    /// The call of this name in the proto file, `Describe` for one.
    pub fn call(&self, name: &str) -> Option<Call> {
        let method = self.interface.methods().find(|method| method.name() == name)?;
        Some(Call { channel: self.channel.clone(), method })
    }
}

/// One call of the interface, to be made with a message.
pub struct Call {
    channel: Channel,
    method: MethodDescriptor,
}

impl Call {
    /// Whether it is answered with a stream of replies.
    pub fn is_followed(&self) -> bool {
        self.method.is_server_streaming()
    }

    /// The message this call takes, or why `json` is none.
    pub fn message(&self, json: Value) -> Result<DynamicMessage, serde_json::Error> {
        DynamicMessage::deserialize(self.method.input(), json)
    }

    pub async fn answered(self, message: DynamicMessage) -> Result<Value, Status> {
        let mut request = versioned(message);
        request.set_timeout(ANSWERED_WITHIN);
        let (mut server, path, messages) = self.ready().await?;
        Ok(as_json(&server.unary(request, path, messages).await?.into_inner()))
    }

    /// The replies from now on, until the machine's server ends them or the stream is dropped.
    pub async fn followed(self, message: DynamicMessage) -> Result<impl Stream<Item = Result<Value, Status>>, Status> {
        let (mut server, path, messages) = self.ready().await?;
        let replies = server.server_streaming(versioned(message), path, messages).await?.into_inner();
        Ok(replies.map(|reply| Ok(as_json(&reply?))))
    }

    async fn ready(self) -> Result<(Grpc<Channel>, PathAndQuery, Messages), Status> {
        let mut server = Grpc::new(self.channel);
        server.ready().await.map_err(|error| Status::unavailable(error.to_string()))?;
        let path = format!("/{}/{}", self.method.parent_service().full_name(), self.method.name());
        let path = PathAndQuery::try_from(path).expect("the proto file's names are plain");
        Ok((server, path, Messages { reply: self.method.output() }))
    }
}

/// A message as a call that carries this program's version of the interface, as a command has to.
fn versioned(message: DynamicMessage) -> Request<DynamicMessage> {
    let mut request = Request::new(message);
    request.metadata_mut().insert(VERSION_KEY, version::current().parse().expect("a version is plain text"));
    request
}

fn as_json(message: &DynamicMessage) -> Value {
    let options = SerializeOptions::new().use_proto_field_name(true).skip_default_fields(false);
    message.serialize_with_options(serde_json::value::Serializer, &options).expect("every message has its JSON")
}

/// The messages of one call on the wire.
struct Messages {
    reply: MessageDescriptor,
}

impl Codec for Messages {
    type Encode = DynamicMessage;
    type Decode = DynamicMessage;
    type Encoder = Requests;
    type Decoder = Replies;

    fn encoder(&mut self) -> Requests {
        Requests
    }

    fn decoder(&mut self) -> Replies {
        Replies(self.reply.clone())
    }
}

struct Requests;

impl Encoder for Requests {
    type Item = DynamicMessage;
    type Error = Status;

    fn encode(&mut self, message: DynamicMessage, wire: &mut EncodeBuf<'_>) -> Result<(), Status> {
        message.encode(wire).map_err(|error| Status::internal(error.to_string()))
    }
}

struct Replies(MessageDescriptor);

impl Decoder for Replies {
    type Item = DynamicMessage;
    type Error = Status;

    fn decode(&mut self, wire: &mut DecodeBuf<'_>) -> Result<Option<DynamicMessage>, Status> {
        let reply = DynamicMessage::decode(self.0.clone(), wire);
        reply.map(Some).map_err(|error| Status::internal(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost_reflect::Value as Field;
    use serde_json::json;

    /// The page reads and writes base64 of the usual alphabet only, which has `+` and `/`.
    #[tokio::test]
    async fn bytes_are_base64_in_a_message_as_in_a_reply() {
        let call = Machine::at("a.machine:1").unwrap().call("WriteObject").unwrap();
        let message = call.message(json!({ "data": "QOL7/w==" })).unwrap();
        let data = message.get_field_by_name("data").unwrap().into_owned();
        assert_eq!(data, Field::Bytes(vec![0x40, 0xE2, 0xFB, 0xFF].into()));
        assert_eq!(as_json(&message)["data"], "QOL7/w==");
    }
}
