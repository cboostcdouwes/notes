//! Trial of a TX/RX loop for EtherCrab: poll() on the raw socket and an eventfd, on one thread.
//! Measured in `split-architecture.draft/crates/polymx-demos/RESULTS.md`, 2026-12-29.
use ethercrab::{PduRx, PduTx};
use std::io;
use std::os::fd::RawFd;
use std::sync::Arc;
use std::task::{Wake, Waker};

struct WakeByEvent(RawFd);
impl Wake for WakeByEvent {
    fn wake(self: Arc<Self>) { self.wake_by_ref() }
    fn wake_by_ref(self: &Arc<Self>) {
        let one = 1u64;
        unsafe { libc::write(self.0, (&raw const one).cast(), 8) };
    }
}

fn check(result: i32) -> io::Result<i32> {
    if result == -1 { Err(io::Error::last_os_error()) } else { Ok(result) }
}

pub fn run(interface: &str, mut tx: PduTx<'_>, mut rx: PduRx<'_>) -> io::Result<()> {
    const ETHERTYPE: u16 = 0x88a4;
    let socket = unsafe {
        let name = std::ffi::CString::new(interface).unwrap();
        let index = libc::if_nametoindex(name.as_ptr());
        if index == 0 { return Err(io::Error::last_os_error()); }
        let socket = check(libc::socket(libc::AF_PACKET, libc::SOCK_RAW | libc::SOCK_NONBLOCK, i32::from(ETHERTYPE.to_be())))?;
        let mut address: libc::sockaddr_ll = std::mem::zeroed();
        address.sll_family = libc::AF_PACKET as u16;
        address.sll_protocol = ETHERTYPE.to_be();
        address.sll_ifindex = index as i32;
        check(libc::bind(socket, (&raw const address).cast(), size_of::<libc::sockaddr_ll>() as u32))?;
        socket
    };
    let event = check(unsafe { libc::eventfd(0, libc::EFD_NONBLOCK) })?;
    let waker = Waker::from(Arc::new(WakeByEvent(event)));
    let mut frame_in = [0u8; 2048];
    loop {
        tx.replace_waker(&waker);
        if tx.should_exit() { return Ok(()); }
        while let Some(frame) = tx.next_sendable_frame() {
            // A frame that cannot be sent is a lost one: the exchange that waits for it times out.
            let _ = frame.send_blocking(|data| {
                if unsafe { libc::write(socket, data.as_ptr().cast(), data.len()) } == -1 {
                    log::debug!("send: {}", io::Error::last_os_error());
                }
                Ok(data.len())
            });
        }
        let mut wait = [
            libc::pollfd { fd: socket, events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: event, events: libc::POLLIN, revents: 0 },
        ];
        if let Err(error) = check(unsafe { libc::poll(wait.as_mut_ptr(), 2, -1) })
            && error.kind() != io::ErrorKind::Interrupted { return Err(error); }
        if wait[1].revents != 0 {
            let mut count = 0u64;
            unsafe { libc::read(event, (&raw mut count).cast(), 8) };
        }
        if wait[0].revents != 0 {
            loop {
                let length = unsafe { libc::read(socket, frame_in.as_mut_ptr().cast(), frame_in.len()) };
                if length <= 0 { break; }
                if let Err(error) = rx.receive_frame(&frame_in[..length as usize]) {
                    log::debug!("receive: {error}");
                }
            }
        }
    }
}
