//! The narrow interface between the EvolOS kernel and its cells.
//!
//! A cell reaches everything through handles. A handle names a kernel object
//! and carries rights, which can only ever be reduced.
#![no_std]

/// Raised whenever a call, a structure or a number below changes its meaning.
pub const ABI_VERSION: u32 = 1;

/// Software interrupt used for kernel calls. Number in `rax`, arguments in
/// `rdi`, `rsi`, `rdx`, `r10`, `r8`, `r9`, result in `rax`.
pub const SYSCALL_VECTOR: u8 = 0x80;

pub const PAGE: u64 = 4096;
pub const MAX_MESSAGE: usize = 1024;
pub const MAX_QUEUE: usize = 32;
pub const MAX_WAIT: usize = 64;
pub const MAX_HANDLES: usize = 256;
/// Objects a cell has created and that still exist, wherever their handles are.
/// Together with the queue limits this bounds the memory of the kernel itself.
pub const MAX_OBJECTS: usize = 320;
/// Channels in the whole system.
pub const MAX_CHANNELS: usize = 256;
pub const MAX_THREADS: usize = 32;
pub const MAX_MAPPINGS: usize = 256;
pub const MAX_DEVICES: usize = 64;
pub const MAX_NAME: usize = 32;
pub const MAX_LOG: usize = 256;

/// Counted against the memory limit of the cell that creates a channel.
pub const CHANNEL_COST: u64 = 2 * (MAX_QUEUE * MAX_MESSAGE) as u64;

/// Deadline value for "wait as long as it takes".
pub const FOREVER: u64 = u64::MAX;

macro_rules! numbered {
    ($(#[$meta:meta])* $name:ident: $repr:ident { $($(#[$item_meta:meta])* $item:ident = $value:literal,)* }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr($repr)]
        pub enum $name { $($(#[$item_meta])* $item = $value,)* }

        impl $name {
            pub fn from_number(number: $repr) -> Option<Self> {
                match number { $($value => Some(Self::$item),)* _ => None }
            }
        }
    };
}

numbered! {
    Call: u64 {
        /// `(code)` Ends the whole cell.
        Exit = 0,
        /// `(text, length)` Writes a line to the kernel log, marked with the cell name.
        Log = 1,
        /// `()` Nanoseconds since the start.
        Time = 2,
        /// `(handle)`
        Close = 3,
        /// `(handle, rights)` A second handle with the same or fewer rights.
        Duplicate = 4,
        /// `(*[u32; 2])` Two connected endpoints.
        ChannelCreate = 5,
        /// `(handle, data, length, handle to move or 0, rights that arrive)` Never blocks.
        Send = 6,
        /// `(handle, buffer, capacity, *u32 for a received handle)` Never blocks. Returns the length.
        Receive = 7,
        /// `(*[u32], count, deadline)` Returns the index of a handle that is ready.
        /// Endpoints are ready with a message or a closed peer, cells once they have ended.
        Wait = 8,
        /// `(bytes)` Zeroed memory, counted against the limit of the cell.
        MemoryCreate = 9,
        /// `(handle, writable)` Returns the address. This memory is never executable.
        MemoryMap = 10,
        /// `(handle)`
        MemorySize = 11,
        /// `(handle)` Bus address of DMA memory.
        MemoryPhysical = 12,
        /// `(entry, stack top, argument)`
        ThreadCreate = 13,
        /// `()` Ends only the calling thread, or the cell with its last thread.
        ThreadExit = 14,
        /// `(address, expected: u32, deadline)` Sleeps while the value is unchanged.
        FutexWait = 15,
        /// `(address, count)` Returns how many threads were woken.
        FutexWake = 16,
        /// `(spawner, *SpawnRequest)` Returns a handle to the new cell.
        CellSpawn = 17,
        /// `(cell)`
        CellKill = 18,
        /// `(cell)` How it ended, see [`ExitReason`].
        CellStatus = 19,
        /// `(hardware, address, bytes, write combining)`
        DeviceMemoryCreate = 20,
        /// `(hardware, first port, count)`
        PortsCreate = 21,
        /// `(ports, offset, width in bytes)`
        PortRead = 22,
        /// `(ports, offset, width in bytes, value)`
        PortWrite = 23,
        /// `(dma, bytes)` Contiguous memory below 4 GB for devices.
        DmaCreate = 24,
        /// `(power, PowerAction)`
        Power = 25,
        /// `(dma, u32[], count)` An authority like `dma`, but only these devices
        /// reach its memory, and nothing else. A device is its bus, device and
        /// function as on PCI. `Denied` if this computer cannot limit devices.
        DmaLimit = 26,
    }
}

numbered! {
    /// Returned as a negative number in `rax`.
    Error: i64 {
        UnknownCall = 1,
        BadHandle = 2,
        WrongType = 3,
        /// The handle exists but lacks the required right.
        Denied = 4,
        BadArgument = 5,
        BadAddress = 6,
        NoMemory = 7,
        /// The queue has no message.
        Empty = 8,
        /// The queue of the other side is full.
        Full = 9,
        /// The other side no longer exists.
        Closed = 10,
        TimedOut = 11,
        TooLarge = 12,
        /// The futex no longer has the expected value.
        Changed = 13,
        Limit = 14,
        StillRunning = 15,
    }
}

impl Error {
    pub fn encode(self) -> u64 {
        (-(self as i64)) as u64
    }

    /// Splits the value in `rax` into result and error.
    pub fn decode(value: u64) -> Result<u64, Error> {
        match (value as i64).checked_neg().and_then(Error::from_number) {
            Some(error) => Err(error),
            None => Ok(value),
        }
    }
}

numbered! {
    /// Lower numbers run first.
    Priority: u32 {
        Driver = 0,
        Interactive = 1,
        Batch = 2,
    }
}

numbered! {
    PowerAction: u64 {
        Shutdown = 0,
        Reboot = 1,
    }
}

/// What a handle allows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct Rights(pub u32);

impl Rights {
    pub const NONE: Rights = Rights(0);
    /// Receive messages, map memory, read ports, query a cell.
    pub const READ: Rights = Rights(1);
    /// Send messages, map memory for writing, write ports.
    pub const WRITE: Rights = Rights(2);
    /// Duplicate the handle or pass it to another cell.
    pub const TRANSFER: Rights = Rights(4);
    /// Use an authority: spawn, create device memory, switch off, end a cell.
    /// Spawning includes handing out any amount of memory to the new cells.
    pub const MANAGE: Rights = Rights(8);
    pub const ALL: Rights = Rights(15);

    pub const fn contains(self, other: Rights) -> bool {
        self.0 & other.0 == other.0
    }

    pub const fn union(self, other: Rights) -> Rights {
        Rights(self.0 | other.0)
    }

    pub const fn intersection(self, other: Rights) -> Rights {
        Rights(self.0 & other.0)
    }
}

/// Argument of [`Call::CellSpawn`]. All listed handles move into the new cell
/// and get the numbers 1, 2, 3 and so on there.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SpawnRequest {
    pub image: u32,
    pub priority: u32,
    pub memory_limit: u64,
    pub name: u64,
    pub name_length: u64,
    pub handles: u64,
    pub handle_count: u64,
}

/// How a cell ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitReason {
    Exited(u32),
    Killed,
    /// Processor exception with its vector, for example 14 for a page fault.
    Fault(u32),
}

impl ExitReason {
    pub fn encode(self) -> u64 {
        match self {
            ExitReason::Exited(code) => u64::from(code),
            ExitReason::Killed => 1 << 32,
            ExitReason::Fault(vector) => 2 << 32 | u64::from(vector),
        }
    }

    pub fn decode(value: u64) -> ExitReason {
        match value >> 32 {
            0 => ExitReason::Exited(value as u32),
            1 => ExitReason::Killed,
            _ => ExitReason::Fault(value as u32),
        }
    }
}

/// Handles the kernel gives to the first cell.
pub mod first {
    pub const SPAWNER: u32 = 1;
    pub const HARDWARE: u32 = 2;
    pub const DMA: u32 = 3;
    pub const POWER: u32 = 4;
    /// Text with one `key value` pair per line.
    pub const BOOT_INFO: u32 = 5;
    /// The boot modules follow in the order of the `module` lines in the boot information.
    pub const MODULES: u32 = 6;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_and_results_do_not_overlap() {
        assert_eq!(Error::decode(Error::Denied.encode()), Err(Error::Denied));
        for value in [0, 1, u64::MAX / 2, 1 << 63] {
            assert_eq!(Error::decode(value), Ok(value));
        }
    }

    #[test]
    fn exit_reasons_survive_encoding() {
        for reason in [
            ExitReason::Exited(7),
            ExitReason::Killed,
            ExitReason::Fault(14),
        ] {
            assert_eq!(ExitReason::decode(reason.encode()), reason);
        }
    }
}
