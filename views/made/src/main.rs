//! Shows one view that EvolOS made in a cell. It has no rights, only a channel
//! to the program with the window.
#![no_std]
#![no_main]

use core::{slice, time::Duration};

use evolos_cell::{Handle, api::Error, log, now, wait};
use evolos_made::Guest;
use evolos_protocol::{
    FromManager, FromView, Link, MANAGER, ROUND, Service, ToManager, ToView, VERSION,
};

type Program = Link<FromView, ToView>;

/// While the program does not read.
const RETRY: Duration = Duration::from_millis(1);

evolos_cell::main!(show, heap: 40 << 20);

fn program(manager: &mut Link<ToManager, FromManager>) -> Program {
    let connect = FromManager::Connect {
        service: Service::View,
        version: VERSION,
    };
    loop {
        wait(&[manager.handle()], None).expect("the manager is gone");
        if let Ok(Some((message, Some(channel)))) = manager.receive()
            && message == connect
        {
            return Link::new(channel);
        }
    }
}

fn map(memory: &Handle) -> Result<&'static mut [u32], Error> {
    let points = memory.size()? as usize / size_of::<u32>();
    let start = memory.map(true)?;
    // SAFETY: Mapped until the cell ends, and all bytes are valid numbers. The
    // program only looks at them after `Drawn`, and nothing changes until `Shown`.
    Ok(unsafe { slice::from_raw_parts_mut(start.cast(), points) })
}

fn serve(program: &mut Program) -> Result<(), Error> {
    let mut view = Guest::default();
    let mut memory: &mut [u32] = &mut [];
    loop {
        for _ in 0..ROUND {
            let Some((event, handle)) = program.receive()? else {
                break;
            };
            if let (ToView::Size { .. }, Some(new)) = (&event, handle) {
                memory = map(&new)?;
            }
            view.take(event, now());
        }
        view.draw(memory, now());
        program.flush()?;
        while !program.is_behind()
            && let Some(message) = view.next_message()
        {
            program.send(&message)?;
        }
        let limit = if program.is_behind() {
            Some(RETRY)
        } else {
            view.rest(now())
        };
        match wait(&[program.handle()], limit) {
            Ok(_) | Err(Error::TimedOut) => {}
            Err(error) => return Err(error),
        }
    }
}

fn show() {
    let mut program = program(&mut Link::new(Handle::given(MANAGER)));
    if let Err(error) = serve(&mut program) {
        log!("the program with the window is gone: {error:?}");
    }
}
