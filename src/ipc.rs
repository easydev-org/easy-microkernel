//! Synchronous endpoint IPC — the other core microkernel primitive.
//!
//! In M1 an endpoint is a mailbox with a bounded queue. A sender must hold a
//! SEND-right capability for the endpoint; the receiver needs RECV. This is the
//! capability-checked alternative to a global syscall namespace.

pub const MSG_WORDS: usize = 8;
pub const QUEUE_LEN: usize = 4;

#[derive(Clone, Copy)]
pub struct Message {
    pub words: [u64; MSG_WORDS],
    pub len: usize,
}

impl Message {
    pub const fn empty() -> Self {
        Message { words: [0; MSG_WORDS], len: 0 }
    }
    pub fn from_slice(data: &[u64]) -> Option<Self> {
        if data.len() > MSG_WORDS {
            return None;
        }
        let mut words = [0u64; MSG_WORDS];
        words[..data.len()].copy_from_slice(data);
        Some(Message { words, len: data.len() })
    }
}

pub struct Endpoint {
    queue: [Message; QUEUE_LEN],
    head: usize,
    tail: usize,
    count: usize,
}

impl Endpoint {
    pub const fn new() -> Self {
        Endpoint { queue: [Message::empty(); QUEUE_LEN], head: 0, tail: 0, count: 0 }
    }

    pub fn send(&mut self, msg: Message) -> Result<(), ()> {
        if self.count == QUEUE_LEN {
            return Err(()); // full (real impl would block the sender)
        }
        self.queue[self.tail] = msg;
        self.tail = (self.tail + 1) % QUEUE_LEN;
        self.count += 1;
        Ok(())
    }

    pub fn recv(&mut self) -> Option<Message> {
        if self.count == 0 {
            return None;
        }
        let m = self.queue[self.head];
        self.head = (self.head + 1) % QUEUE_LEN;
        self.count -= 1;
        Some(m)
    }
}
