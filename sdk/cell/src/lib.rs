//! What a cell needs to live: kernel calls, a heap, threads and a log.
//!
//! On a development computer the same crate compiles without the parts that
//! only exist inside of a cell, so the logic of a cell can be tested there.
#![no_std]

extern crate alloc;

#[cfg(not(target_env = "musl"))]
pub mod fake;
#[cfg(target_env = "musl")]
mod memory;
mod shared;
#[cfg(target_env = "musl")]
mod start;
pub mod sync;

use alloc::{string::String, vec::Vec};
#[cfg(target_arch = "x86_64")]
use core::arch::asm;
use core::{fmt, marker::PhantomData, mem::ManuallyDrop, time::Duration};
pub use evolos_api as api;
use evolos_api::{
    Call, Error, ExitReason, FOREVER, MAX_LOG, MAX_MESSAGE, PowerAction, Priority, Rights,
    SpawnRequest,
};
pub use shared::{DeviceMemory, Memory, Shared};
#[cfg(target_env = "musl")]
pub use start::start;

/// Defines the entry of the program. The heap has a fixed size and counts
/// against the memory limit of the cell.
#[macro_export]
macro_rules! main {
    ($main:path, heap: $bytes:expr) => {
        #[cfg(target_env = "musl")]
        #[unsafe(no_mangle)]
        extern "C" fn _start() -> ! {
            $crate::start($main, $bytes)
        }
    };
}

/// # Safety
/// Addresses in the arguments must be valid for what the call does with them.
unsafe fn call(call: Call, arguments: [u64; 6]) -> Result<u64, Error> {
    // SAFETY: Guaranteed by the caller.
    Error::decode(unsafe { raw_call(call as u64, arguments) })
}

/// For calls whose arguments are only numbers.
fn plain(number: Call, arguments: [u64; 4]) -> Result<u64, Error> {
    let [a, b, c, d] = arguments;
    // SAFETY: Only used with calls that do not touch memory of the cell.
    unsafe { call(number, [a, b, c, d, 0, 0]) }
}

/// Any call with any arguments, to test the kernel.
///
/// # Safety
/// The call must not damage memory this cell still needs.
pub unsafe fn raw_call(number: u64, arguments: [u64; 6]) -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        let [a, b, c, d, e, f] = arguments;
        let result;
        // SAFETY: Guaranteed by the caller. All registers except `rax` survive.
        unsafe {
            asm!(
                "int 0x80",
                inlateout("rax") number => result,
                in("rdi") a, in("rsi") b, in("rdx") c, in("r10") d, in("r8") e, in("r9") f,
                options(nostack)
            );
        }
        result
    }
    #[cfg(not(target_arch = "x86_64"))]
    unimplemented!("kernel call {number} {arguments:?} on a development computer")
}

pub fn exit(code: u32) -> ! {
    let _ = plain(Call::Exit, [code.into(), 0, 0, 0]);
    unreachable!("the cell has ended")
}

/// Time since the start of the system.
pub fn now() -> Duration {
    Duration::from_nanos(plain(Call::Time, [0; 4]).unwrap_or(0))
}

/// A number nobody can guess, if the processor offers one.
#[cfg(target_arch = "x86_64")]
pub fn random() -> u64 {
    use core::arch::x86_64::{__cpuid, _rdtsc};
    const HAS_RANDOM: u32 = 1 << 30;
    const ATTEMPTS: usize = 10;
    if __cpuid(1).ecx & HAS_RANDOM != 0 {
        for _ in 0..ATTEMPTS {
            let (value, valid): (u64, u8);
            // SAFETY: The processor has this instruction.
            unsafe {
                asm!("rdrand {}", "setc {}", out(reg) value, out(reg_byte) valid,
                    options(nomem, nostack));
            }
            if valid == 1 {
                return value;
            }
        }
    }
    // SAFETY: Every processor with 64 bits has this counter.
    let counter = unsafe { _rdtsc() };
    counter.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ now().as_nanos() as u64
}

fn deadline(limit: Option<Duration>) -> u64 {
    limit.map_or(FOREVER, |limit| (now() + limit).as_nanos() as u64)
}

pub fn sleep(time: Duration) {
    let _ = wait(&[], Some(time));
}

/// Waits until one of the handles is ready and returns its index.
pub fn wait(handles: &[&Handle], limit: Option<Duration>) -> Result<usize, Error> {
    let numbers: Vec<u32> = handles.iter().map(|handle| handle.0).collect();
    // SAFETY: The list is valid for the call.
    let index = unsafe {
        call(
            Call::Wait,
            [
                numbers.as_ptr() as u64,
                numbers.len() as u64,
                deadline(limit),
                0,
                0,
                0,
            ],
        )
    }?;
    Ok(index as usize)
}

/// Writes a line to the log of the kernel.
#[macro_export]
macro_rules! log {
    ($($part:tt)*) => { $crate::log_line(format_args!($($part)*)) };
}

pub fn log_line(line: fmt::Arguments) {
    struct Line {
        text: [u8; MAX_LOG],
        length: usize,
    }
    impl fmt::Write for Line {
        fn write_str(&mut self, part: &str) -> fmt::Result {
            let room = &mut self.text[self.length..];
            let bytes = part.len().min(room.len());
            room[..bytes].copy_from_slice(&part.as_bytes()[..bytes]);
            self.length += bytes;
            Ok(())
        }
    }
    let mut buffer = Line {
        text: [0; MAX_LOG],
        length: 0,
    };
    let _ = fmt::write(&mut buffer, line);
    // SAFETY: The text is valid for the call.
    let _ = unsafe {
        call(
            Call::Log,
            [
                buffer.text.as_ptr() as u64,
                buffer.length as u64,
                0,
                0,
                0,
                0,
            ],
        )
    };
}

/// A right to use something. Closed when it goes out of scope.
#[derive(Debug, PartialEq, Eq)]
pub struct Handle(u32);

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = plain(Call::Close, [self.0.into(), 0, 0, 0]);
    }
}

/// A message and the handle that came with it.
pub type Received = (Vec<u8>, Option<Handle>);

/// How to start a cell.
pub struct Spawn<'a> {
    pub name: &'a str,
    pub image: &'a Handle,
    pub priority: Priority,
    pub memory_limit: u64,
    /// Become the handles 1, 2, 3 and so on of the new cell.
    pub handles: Vec<Handle>,
}

impl Handle {
    /// A handle this cell received at its start. Numbers begin with 1. Call it
    /// only once per number, because the result owns the handle.
    pub fn given(number: u32) -> Handle {
        Handle(number)
    }

    pub fn number(&self) -> u32 {
        self.0
    }

    /// Leaves the handle open and returns its number.
    fn into_number(self) -> u32 {
        ManuallyDrop::new(self).0
    }

    pub fn duplicate(&self, rights: Rights) -> Result<Handle, Error> {
        plain(Call::Duplicate, [self.0.into(), rights.0.into(), 0, 0])
            .map(|number| Handle(number as u32))
    }

    // Channels

    pub fn channel() -> Result<(Handle, Handle), Error> {
        let mut pair = [0u32; 2];
        // SAFETY: The target has room for two numbers.
        unsafe {
            call(
                Call::ChannelCreate,
                [pair.as_mut_ptr() as u64, 0, 0, 0, 0, 0],
            )
        }?;
        Ok((Handle(pair[0]), Handle(pair[1])))
    }

    /// Fails with [`Error::Full`] instead of waiting. A failed call closes the
    /// handle that should have moved. It arrives with the given rights at most.
    pub fn send(&self, message: &[u8], mut moved: Option<(Handle, Rights)>) -> Result<(), Error> {
        self.offer(message, &mut moved)
    }

    /// Like [`Handle::send`], but a failed call leaves the handle where it is.
    pub fn offer(&self, message: &[u8], moved: &mut Option<(Handle, Rights)>) -> Result<(), Error> {
        let (number, rights) = moved
            .as_ref()
            .map_or((0, 0), |(handle, rights)| (handle.0, rights.0));
        // SAFETY: The message is valid for the call.
        unsafe {
            call(
                Call::Send,
                [
                    self.0.into(),
                    message.as_ptr() as u64,
                    message.len() as u64,
                    number.into(),
                    rights.into(),
                    0,
                ],
            )
        }?;
        moved.take().map(|(handle, _)| handle.into_number());
        Ok(())
    }

    /// The next message, or `None` if there is none yet.
    pub fn receive(&self) -> Result<Option<Received>, Error> {
        let mut message = alloc::vec![0; MAX_MESSAGE];
        let mut moved = 0u32;
        // SAFETY: Both targets are valid for the call.
        let received = unsafe {
            call(
                Call::Receive,
                [
                    self.0.into(),
                    message.as_mut_ptr() as u64,
                    message.len() as u64,
                    (&raw mut moved) as u64,
                    0,
                    0,
                ],
            )
        };
        match received {
            Ok(bytes) => {
                message.truncate(bytes as usize);
                Ok(Some((message, (moved != 0).then_some(Handle(moved)))))
            }
            Err(Error::Empty) => Ok(None),
            Err(error) => Err(error),
        }
    }

    // Memory

    pub fn memory(bytes: u64) -> Result<Handle, Error> {
        plain(Call::MemoryCreate, [bytes, 0, 0, 0]).map(|number| Handle(number as u32))
    }

    pub fn size(&self) -> Result<u64, Error> {
        plain(Call::MemorySize, [self.0.into(), 0, 0, 0])
    }

    /// Makes the memory visible until the cell ends, even without the handle.
    pub fn map(&self, writable: bool) -> Result<*mut u8, Error> {
        plain(Call::MemoryMap, [self.0.into(), writable.into(), 0, 0])
            .map(|address| address as *mut u8)
    }

    /// Maps memory that nobody changes any more.
    ///
    /// # Safety
    /// No cell may write to the memory while this one uses it.
    pub unsafe fn map_constant(&self) -> Result<&'static [u8], Error> {
        let bytes = self.size()? as usize;
        let start = self.map(false)?;
        // SAFETY: The kernel mapped at least this much.
        Ok(unsafe { core::slice::from_raw_parts(start, bytes) })
    }

    /// Memory only for this cell, outside of its heap and until it ends.
    pub fn own_memory(bytes: usize) -> Result<&'static mut [u8], Error> {
        let start = Self::memory(bytes as u64)?.map(true)?;
        // SAFETY: The kernel mapped at least this much, and nobody else knows it.
        Ok(unsafe { core::slice::from_raw_parts_mut(start, bytes) })
    }

    /// Address of DMA memory as a device sees it.
    pub fn physical(&self) -> Result<u64, Error> {
        plain(Call::MemoryPhysical, [self.0.into(), 0, 0, 0])
    }

    // Devices

    pub fn device_memory(&self, address: u64, bytes: u64, combine: bool) -> Result<Handle, Error> {
        plain(
            Call::DeviceMemoryCreate,
            [self.0.into(), address, bytes, combine.into()],
        )
        .map(|number| Handle(number as u32))
    }

    /// An authority for memory that only these devices reach. They reach nothing
    /// else from then on. `Denied` if this PC cannot limit devices.
    pub fn dma_for(&self, devices: &[u16]) -> Result<Handle, Error> {
        let numbers: Vec<u32> = devices.iter().map(|&device| device.into()).collect();
        // SAFETY: The numbers are valid for the call.
        unsafe {
            call(
                Call::DmaLimit,
                [
                    self.0.into(),
                    numbers.as_ptr() as u64,
                    numbers.len() as u64,
                    0,
                    0,
                    0,
                ],
            )
        }
        .map(|number| Handle(number as u32))
    }

    pub fn dma_memory(&self, bytes: u64) -> Result<Handle, Error> {
        plain(Call::DmaCreate, [self.0.into(), bytes, 0, 0]).map(|number| Handle(number as u32))
    }

    pub fn ports(&self, first: u16, count: u16) -> Result<Handle, Error> {
        plain(
            Call::PortsCreate,
            [self.0.into(), first.into(), count.into(), 0],
        )
        .map(|number| Handle(number as u32))
    }

    pub fn port_read(&self, offset: u16, width: u8) -> Result<u32, Error> {
        plain(
            Call::PortRead,
            [self.0.into(), offset.into(), width.into(), 0],
        )
        .map(|value| value as u32)
    }

    pub fn port_write(&self, offset: u16, width: u8, value: u32) -> Result<(), Error> {
        plain(
            Call::PortWrite,
            [self.0.into(), offset.into(), width.into(), value.into()],
        )
        .map(drop)
    }

    pub fn power(&self, action: PowerAction) -> Result<(), Error> {
        plain(Call::Power, [self.0.into(), action as u64, 0, 0]).map(drop)
    }

    // Cells

    /// If this fails, the handles for the new cell are closed.
    pub fn spawn(&self, spawn: Spawn) -> Result<Handle, Error> {
        let numbers: Vec<u32> = spawn.handles.iter().map(|handle| handle.0).collect();
        let request = SpawnRequest {
            image: spawn.image.0,
            priority: spawn.priority as u32,
            memory_limit: spawn.memory_limit,
            name: spawn.name.as_ptr() as u64,
            name_length: spawn.name.len() as u64,
            handles: numbers.as_ptr() as u64,
            handle_count: numbers.len() as u64,
        };
        // SAFETY: The request and everything it names is valid for the call.
        let cell = unsafe {
            call(
                Call::CellSpawn,
                [self.0.into(), (&raw const request) as u64, 0, 0, 0, 0],
            )
        }?;
        spawn.handles.into_iter().for_each(|handle| {
            handle.into_number();
        });
        Ok(Handle(cell as u32))
    }

    pub fn kill(&self) -> Result<(), Error> {
        plain(Call::CellKill, [self.0.into(), 0, 0, 0]).map(drop)
    }

    /// How the cell ended, or `None` while it runs.
    pub fn ending(&self) -> Result<Option<ExitReason>, Error> {
        match plain(Call::CellStatus, [self.0.into(), 0, 0, 0]) {
            Ok(reason) => Ok(Some(ExitReason::decode(reason))),
            Err(Error::StillRunning) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

/// Starts a thread with its own stack. The stack stays reserved until the cell
/// ends, so threads are meant to live long.
pub fn spawn_thread<F: FnOnce() + Send + 'static>(stack_bytes: u64, body: F) -> Result<(), Error> {
    extern "C" fn enter<F: FnOnce()>(body: *mut F) -> ! {
        // SAFETY: Made by `into_raw` below, and only this thread knows it.
        let body = unsafe { alloc::boxed::Box::from_raw(body) };
        body();
        let _ = plain(Call::ThreadExit, [0; 4]);
        unreachable!("the thread has ended")
    }

    let stack = Handle::memory(stack_bytes)?;
    let bytes = stack.size()?;
    let top = stack.map(true)? as u64 + bytes;
    let body = alloc::boxed::Box::into_raw(alloc::boxed::Box::new(body));
    let entry: extern "C" fn(*mut F) -> ! = enter::<F>;
    // SAFETY: Entry and stack are valid, the argument belongs to the thread.
    let created = unsafe {
        call(
            Call::ThreadCreate,
            [entry as usize as u64, top, body as u64, 0, 0, 0],
        )
    };
    if created.is_err() {
        // SAFETY: No thread received it.
        drop(unsafe { alloc::boxed::Box::from_raw(body) });
    }
    created.map(drop)
}

/// Access to the registers of a device. Every access really happens, in order.
#[derive(Clone, Copy)]
pub struct Registers<'a> {
    base: *mut u8,
    bytes: usize,
    memory: PhantomData<&'a ()>,
}

// SAFETY: Device registers have no owner, and every access is a single one.
unsafe impl Send for Registers<'_> {}

impl Registers<'_> {
    pub fn map(memory: &Handle) -> Result<Registers<'static>, Error> {
        Self::map_as(memory, true)
    }

    /// For memory of another cell. Writing to it ends this one.
    pub fn map_to_read(memory: &Handle) -> Result<Registers<'static>, Error> {
        Self::map_as(memory, false)
    }

    fn map_as(memory: &Handle, writable: bool) -> Result<Registers<'static>, Error> {
        Ok(Registers {
            base: memory.map(writable)?,
            bytes: memory.size()? as usize,
            memory: PhantomData,
        })
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    fn place<T>(&self, offset: usize) -> *mut T {
        let end = offset.checked_add(size_of::<T>());
        assert!(end.is_some_and(|end| end <= self.bytes) && offset.is_multiple_of(align_of::<T>()));
        // SAFETY: Checked to be inside of the mapping.
        unsafe { self.base.add(offset).cast() }
    }

    pub fn read<T: Word>(&self, offset: usize) -> T {
        // SAFETY: `place` checked the address.
        unsafe { T::load(self.place(offset)) }
    }

    pub fn write<T: Word>(&self, offset: usize, value: T) {
        // SAFETY: `place` checked the address.
        unsafe { value.store(self.place(offset)) }
    }

    /// See [`DeviceMemory::flush`].
    fn flush(&self, offset: usize, bytes: usize) {
        /// Every processor with 64 bits has lines of this size or larger ones.
        const LINE: usize = 64;
        for at in (offset / LINE * LINE..offset + bytes).step_by(LINE) {
            let _place: *mut u8 = self.place(at);
            // SAFETY: `place` checked the address. This changes no memory.
            #[cfg(target_arch = "x86_64")]
            unsafe {
                asm!("clflush [{}]", in(reg) _place, options(nostack, preserves_flags))
            };
        }
        // SAFETY: Only waits until all lines are in the memory.
        #[cfg(target_arch = "x86_64")]
        unsafe {
            asm!("mfence", options(nostack, preserves_flags))
        };
    }
}

/// What one access can move. The instructions are fixed, because the compiler
/// may merge a volatile access with others into one that hypervisors do not know.
pub trait Word: Copy {
    /// # Safety
    /// The place is mapped and aligned.
    unsafe fn load(place: *const Self) -> Self;
    /// # Safety
    /// The place is mapped for writing and aligned.
    unsafe fn store(self, place: *mut Self);
}

#[cfg(target_arch = "x86_64")]
macro_rules! words {
    ($($word:ty, $class:ident, $size:literal, $register:literal;)*) => {$(
        impl Word for $word {
            unsafe fn load(place: *const Self) -> Self {
                let value;
                // SAFETY: Given by the caller.
                unsafe {
                    asm!(
                        concat!("mov ", $register, ", ", $size, " ptr [{place}]"),
                        place = in(reg) place,
                        value = out($class) value,
                        options(nostack, preserves_flags, readonly),
                    );
                }
                value
            }

            unsafe fn store(self, place: *mut Self) {
                // SAFETY: Given by the caller.
                unsafe {
                    asm!(
                        concat!("mov ", $size, " ptr [{place}], ", $register),
                        place = in(reg) place,
                        value = in($class) self,
                        options(nostack, preserves_flags),
                    );
                }
            }
        }
    )*};
}

#[cfg(not(target_arch = "x86_64"))]
macro_rules! words {
    ($($word:ty, $class:ident, $size:literal, $register:literal;)*) => {$(
        impl Word for $word {
            unsafe fn load(place: *const Self) -> Self {
                // SAFETY: Given by the caller.
                unsafe { place.read_volatile() }
            }

            unsafe fn store(self, place: *mut Self) {
                // SAFETY: Given by the caller.
                unsafe { place.write_volatile(self) }
            }
        }
    )*};
}

words! {
    u8, reg_byte, "byte", "{value}";
    u16, reg, "word", "{value:x}";
    u32, reg, "dword", "{value:e}";
    u64, reg, "qword", "{value:r}";
}

/// Reads text such as the boot information.
pub fn text(memory: &Handle) -> Result<String, Error> {
    // SAFETY: Boot modules and programs never change.
    let bytes = unsafe { memory.map_constant() }?;
    Ok(String::from_utf8_lossy(bytes).into_owned())
}
