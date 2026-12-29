//! The gRPC services a machine has beside the interface, served on the same address.

use std::convert::Infallible;
use tonic::body::BoxBody;
use tonic::codegen::{Service, http};
use tonic::server::NamedService;
use tonic::service::Routes;

/// A machine's own gRPC services, for [`serve`](crate::serve) to serve beside the interface.
/// The default is none.
#[derive(Debug, Clone, Default)]
pub struct ExtraServices {
    pub(crate) routes: Routes,
    pub(crate) descriptor_sets: Vec<&'static [u8]>,
}

impl ExtraServices {
    /// Adds `service`, as tonic generated it. `descriptor_set` is the encoded descriptor set of
    /// the proto files it was generated from, which reflection answers from.
    ///
    /// # Panics
    ///
    /// If a service of the same name was added before.
    pub fn with<S>(mut self, service: S, descriptor_set: &'static [u8]) -> ExtraServices
    where
        S: Service<http::Request<BoxBody>, Response = http::Response<BoxBody>, Error = Infallible>
            + NamedService
            + Clone
            + Send
            + 'static,
        S::Future: Send + 'static,
    {
        self.routes = self.routes.add_service(service);
        self.descriptor_sets.push(descriptor_set);
        self
    }
}
