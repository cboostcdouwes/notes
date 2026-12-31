//! A machine on the real cycle thread, served on a free port of this computer, for a test of the
//! connections to it or of what needs real time. Anything else is tested on a
//! [`SharedCycle`](crate::stepped_cycle::SharedCycle).

use crate::wait_until_in_control;
use ethercat_port::Port;
use ethercat_realtime::{Config, CycleThread, RealtimeConfig, SimBus, SimDevice, start};
use std::net::{SocketAddr, TcpListener};
use std::pin::Pin;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

/// Comes once the serving is told to end.
pub type ToldToEnd = Pin<Box<dyn Future<Output = ()> + Send>>;

/// `E` is what ends the serving other than being told to.
pub struct ServedMachine<E> {
    pub address: SocketAddr,
    /// Tells the serving to end, also when it is dropped.
    pub stop: oneshot::Sender<()>,
    pub serving: JoinHandle<Result<(), E>>,
    pub cycle: CycleThread,
}

impl<E: std::fmt::Debug + Send + 'static> ServedMachine<E> {
    /// `serve` serves the machine behind the port to the listener's connections. Called in a test's
    /// runtime.
    pub fn start<Serving>(
        config: Config,
        ring: Vec<Box<dyn SimDevice>>,
        serve: impl FnOnce(Port, TcpListener, ToldToEnd) -> Serving,
    ) -> ServedMachine<E>
    where
        Serving: Future<Output = Result<(), E>> + Send + 'static,
    {
        let (bus, sim) = SimBus::with_ring(ring, config.period());
        let (port, cycle) = start(config, bus, RealtimeConfig::default()).expect("the machine starts");
        wait_until_in_control(&sim);
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let address = listener.local_addr().expect("it is bound");
        let (stop, stopped) = oneshot::channel();
        let serving = tokio::spawn(serve(port, listener, Box::pin(async { drop(stopped.await) })));
        ServedMachine { address, stop, serving, cycle }
    }

    /// Ends the serving, which has had no error, and then the cycle.
    pub async fn end(self) {
        drop(self.stop);
        self.serving.await.expect("the serving does not panic").expect("it had no error");
        end(self.cycle);
    }
}

pub fn end(cycle: CycleThread) {
    cycle.stop();
    cycle.join();
}
