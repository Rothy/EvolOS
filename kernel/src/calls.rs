use alloc::{string::String, vec, vec::Vec};
use core::mem::{offset_of, size_of};
use evolos_api::{
    CHANNEL_COST, Call, Error, ExitReason, MAX_CHANNELS, MAX_DEVICES, MAX_HANDLES, MAX_LOG,
    MAX_MAPPINGS, MAX_MESSAGE, MAX_NAME, MAX_QUEUE, MAX_THREADS, MAX_WAIT, PAGE, PowerAction,
    Priority, Rights, SpawnRequest,
};

use crate::{
    Caching, Charge, Endpoint, Handle, Id, Kernel, Machine, Memory, Message, Object, State,
};

impl<M: Machine> Kernel<M> {
    /// Carries out a kernel call of the thread that runs on `cpu`.
    pub fn call(&mut self, cpu: usize, number: u64, arguments: [u64; 6]) {
        let Some(thread) = self.cpus[cpu].current else {
            return;
        };
        let cell = self.threads[thread].cell;
        let result = match Call::from_number(number) {
            Some(call) => self.execute(cpu, cell, call, arguments),
            None => Err(Error::UnknownCall),
        };
        // The thread is gone or waits, then somebody else delivers the result.
        if self.cpus[cpu].current == Some(thread) {
            let value = result.unwrap_or_else(Error::encode);
            self.machine
                .context_result(&mut self.threads[thread].context, value);
        }
    }

    fn execute(
        &mut self,
        cpu: usize,
        cell: Id,
        call: Call,
        [a, b, c, d, e, _]: [u64; 6],
    ) -> Result<u64, Error> {
        match call {
            Call::Exit => self.end_cell(cell, ExitReason::Exited(a as u32), cpu),
            Call::Log => {
                let text = self.copy_in(cell, a, b, MAX_LOG)?;
                let text: String = String::from_utf8_lossy(&text)
                    .chars()
                    .map(|letter| if letter.is_control() { ' ' } else { letter })
                    .collect();
                self.machine
                    .log(format_args!("[{}] {text}", self.cell(cell).name));
            }
            Call::Time => return Ok(self.machine.now()),
            Call::Close => {
                let handle = self.handle(cell, a, Rights::NONE)?;
                self.cell_mut(cell).handles[a as usize] = None;
                self.release(handle.object);
            }
            Call::Duplicate => {
                let handle = self.handle(cell, a, Rights::TRANSFER)?;
                let rights = handle.rights.intersection(Rights(b as u32));
                let copy = Handle { rights, ..handle };
                let number = self.insert_handle(cell, copy)?;
                self.objects[handle.object].references += 1;
                return Ok(number.into());
            }
            Call::ChannelCreate => return self.channel_create(cell, a),
            Call::Send => return self.send(cell, a, [b, c], d, Rights(e as u32)),
            Call::Receive => return self.receive(cell, a, b, c, d),
            Call::Wait => return self.wait(cpu, cell, a, b, c),
            Call::MemoryCreate => return self.memory_create(cell, a, None),
            Call::MemoryMap => return self.memory_map(cell, a, b != 0),
            Call::MemorySize => {
                let handle = self.handle(cell, a, Rights::NONE)?;
                return Ok(self.memory(handle)?.bytes);
            }
            Call::MemoryPhysical => {
                let handle = self.handle(cell, a, Rights::MANAGE)?;
                let Object::Memory(memory) = &mut self.objects[handle.object].object else {
                    return Err(Error::WrongType);
                };
                if memory.authority.is_none() {
                    return Err(Error::Denied);
                }
                memory.exposed = true;
                return Ok(memory.extents[0].address);
            }
            Call::ThreadCreate => {
                if !self.machine.is_user_address(a) || !self.machine.is_user_address(b) {
                    return Err(Error::BadAddress);
                }
                if self.cell(cell).threads >= MAX_THREADS {
                    return Err(Error::Limit);
                }
                self.add_thread(cell, a, b, c);
            }
            Call::ThreadExit => {
                let thread = self.cpus[cpu].current.expect("a thread is running");
                self.remove_thread(thread);
                if self.cell(cell).threads == 0 {
                    self.end_cell(cell, ExitReason::Exited(0), cpu);
                }
            }
            Call::FutexWait => {
                let place = self.futex(cell, a)?;
                let mut value = [0; 4];
                self.copy_to(cell, a, &mut value)?;
                if u32::from_le_bytes(value) != b as u32 {
                    return Err(Error::Changed);
                }
                self.check_deadline(c)?;
                self.block(cpu, State::Futex(place, c));
            }
            Call::FutexWake => {
                let place = self.futex(cell, a)?;
                let waiting: Vec<Id> = self
                    .threads
                    .iter()
                    .filter(|(_, thread)| {
                        matches!(thread.state, State::Futex(waited, _) if waited == place)
                    })
                    .map(|(id, _)| id)
                    .take(usize::try_from(b).unwrap_or(usize::MAX))
                    .collect();
                for &thread in &waiting {
                    self.wake(thread, 0);
                }
                return Ok(waiting.len() as u64);
            }
            Call::CellSpawn => return self.cell_spawn(cell, a, b),
            Call::CellKill => {
                let target = self.cell_handle(cell, a, Rights::MANAGE)?;
                self.end_cell(target, ExitReason::Killed, cpu);
            }
            Call::CellStatus => {
                let target = self.cell(self.cell_handle(cell, a, Rights::READ)?);
                return match target.ending {
                    Some(reason) if target.space.is_none() => Ok(reason.encode()),
                    _ => Err(Error::StillRunning),
                };
            }
            Call::DeviceMemoryCreate => {
                self.authority(cell, a, |object| matches!(object, Object::Hardware))?;
                let aligned = b.is_multiple_of(PAGE) && c.is_multiple_of(PAGE) && c > 0;
                if !aligned || b.checked_add(c).is_none() {
                    return Err(Error::BadArgument);
                }
                if !self.machine.is_device_memory(b, c) {
                    return Err(Error::Denied);
                }
                let caching = if d == 0 {
                    Caching::Device
                } else {
                    Caching::WriteCombining
                };
                let memory = Memory::fixed(b, c, caching);
                let charge = self.charge(cell, 0)?;
                return self.give_new(cell, Object::Memory(memory), charge);
            }
            Call::PortsCreate => {
                self.authority(cell, a, |object| matches!(object, Object::Hardware))?;
                if c == 0 || b.checked_add(c).is_none_or(|end| end > 0x1_0000) {
                    return Err(Error::BadArgument);
                }
                let ports = Object::Ports {
                    first: b as u16,
                    count: c as u16,
                };
                let charge = self.charge(cell, 0)?;
                return self.give_new(cell, ports, charge);
            }
            Call::PortRead => {
                let port = self.port(cell, a, b, c, Rights::READ)?;
                return Ok(self.machine.port_read(port, c));
            }
            Call::PortWrite => {
                let port = self.port(cell, a, b, c, Rights::WRITE)?;
                self.machine.port_write(port, c, d);
            }
            Call::DmaCreate => {
                self.authority(cell, a, |object| matches!(object, Object::Dma(_)))?;
                let authority = self.handle(cell, a, Rights::MANAGE)?.object;
                return self.memory_create(cell, b, Some(authority));
            }
            Call::DmaLimit => {
                self.authority(cell, a, |object| matches!(object, Object::Dma(None)))?;
                let devices = self
                    .copy_numbers(cell, b, c, MAX_DEVICES)?
                    .into_iter()
                    .map(|device| u16::try_from(device).map_err(|_| Error::BadArgument))
                    .collect::<Result<Vec<u16>, Error>>()?;
                let charge = self.charge(cell, 0)?;
                let domain = self.machine.domain_create(&devices);
                let domain = domain.inspect_err(|_| self.refund(charge))?;
                return self.give_new(cell, Object::Dma(Some(domain)), charge);
            }
            Call::Power => {
                self.authority(cell, a, |object| matches!(object, Object::Power))?;
                let action = PowerAction::from_number(b).ok_or(Error::BadArgument)?;
                self.machine.power(action);
            }
        }
        Ok(0)
    }

    // Access to the memory of a cell

    fn space(&self, cell: Id) -> &M::Space {
        let space = &self.cell(cell).space;
        space.as_ref().expect("a running cell has a space")
    }

    fn copy_to(&self, cell: Id, address: u64, buffer: &mut [u8]) -> Result<(), Error> {
        if self.machine.read(self.space(cell), address, buffer) {
            Ok(())
        } else {
            Err(Error::BadAddress)
        }
    }

    fn copy_in(&self, cell: Id, address: u64, bytes: u64, max: usize) -> Result<Vec<u8>, Error> {
        if bytes > max as u64 {
            return Err(Error::TooLarge);
        }
        let mut data = vec![0; bytes as usize];
        self.copy_to(cell, address, &mut data)?;
        Ok(data)
    }

    fn copy_numbers(
        &self,
        cell: Id,
        address: u64,
        count: u64,
        max: usize,
    ) -> Result<Vec<u64>, Error> {
        if count > max as u64 {
            return Err(Error::TooLarge);
        }
        let data = self.copy_in(cell, address, count * 4, max * 4)?;
        Ok(data
            .as_chunks()
            .0
            .iter()
            .map(|&number| u32::from_le_bytes(number).into())
            .collect())
    }

    fn copy_out(&self, cell: Id, address: u64, data: &[u8]) -> Result<(), Error> {
        if self.machine.write(self.space(cell), address, data) {
            Ok(())
        } else {
            Err(Error::BadAddress)
        }
    }

    // Checks

    fn memory(&self, handle: Handle) -> Result<&Memory, Error> {
        match &self.objects[handle.object].object {
            Object::Memory(memory) => Ok(memory),
            _ => Err(Error::WrongType),
        }
    }

    fn endpoint(&mut self, id: Id) -> Result<&mut Endpoint, Error> {
        match &mut self.objects[id].object {
            Object::Endpoint(endpoint) => Ok(endpoint),
            _ => Err(Error::WrongType),
        }
    }

    fn cell_handle(&self, cell: Id, number: u64, rights: Rights) -> Result<Id, Error> {
        let handle = self.handle(cell, number, rights)?;
        match self.objects[handle.object].object {
            Object::Cell(_) => Ok(handle.object),
            _ => Err(Error::WrongType),
        }
    }

    fn authority(
        &self,
        cell: Id,
        number: u64,
        expected: fn(&Object<M>) -> bool,
    ) -> Result<(), Error> {
        let handle = self.handle(cell, number, Rights::MANAGE)?;
        if expected(&self.objects[handle.object].object) {
            Ok(())
        } else {
            Err(Error::WrongType)
        }
    }

    fn port(
        &self,
        cell: Id,
        number: u64,
        offset: u64,
        width: u64,
        rights: Rights,
    ) -> Result<u16, Error> {
        let handle = self.handle(cell, number, rights)?;
        let Object::Ports { first, count } = self.objects[handle.object].object else {
            return Err(Error::WrongType);
        };
        let fits = offset
            .checked_add(width)
            .is_some_and(|end| end <= u64::from(count));
        if !matches!(width, 1 | 2 | 4) || !fits {
            return Err(Error::BadArgument);
        }
        Ok(first + offset as u16)
    }

    fn futex(&self, cell: Id, address: u64) -> Result<u64, Error> {
        if !address.is_multiple_of(4) {
            return Err(Error::BadArgument);
        }
        self.machine
            .physical(self.space(cell), address)
            .ok_or(Error::BadAddress)
    }

    fn check_deadline(&self, deadline: u64) -> Result<(), Error> {
        if deadline <= self.machine.now() {
            return Err(Error::TimedOut);
        }
        Ok(())
    }

    // Larger calls

    /// Gives a new object with all rights to the cell.
    fn give_new(&mut self, cell: Id, object: Object<M>, charge: Charge) -> Result<u64, Error> {
        let object = self.new_object(object);
        self.objects[object].charge = charge;
        let handle = Handle {
            object,
            rights: Rights::ALL,
        };
        match self.insert_handle(cell, handle) {
            Ok(number) => Ok(number.into()),
            Err(error) => {
                self.release(object);
                Err(error)
            }
        }
    }

    fn channel_create(&mut self, cell: Id, target: u64) -> Result<u64, Error> {
        let endpoints = self
            .objects
            .iter()
            .filter(|(_, slot)| matches!(slot.object, Object::Endpoint(_)));
        if endpoints.count() >= 2 * MAX_CHANNELS {
            return Err(Error::NoMemory);
        }
        let mut numbers = [0; 2];
        for number in &mut numbers {
            let created = self.charge(cell, CHANNEL_COST / 2).and_then(|charge| {
                self.give_new(cell, Object::Endpoint(Endpoint::default()), charge)
            });
            match created {
                Ok(created) => *number = created,
                Err(error) => {
                    self.take_back(cell, numbers);
                    return Err(error);
                }
            }
        }
        let [first, second] =
            numbers.map(|number| self.handle(cell, number, Rights::NONE).unwrap().object);
        self.endpoint(first)?.peer = Some(second);
        self.endpoint(second)?.peer = Some(first);
        let bytes = numbers.map(|number| (number as u32).to_le_bytes());
        self.copy_out(cell, target, bytes.as_flattened())
            .inspect_err(|_| self.take_back(cell, numbers))?;
        Ok(0)
    }

    fn take_back(&mut self, cell: Id, numbers: [u64; 2]) {
        for number in numbers {
            if let Some(handle) = self.cell_mut(cell).handles[number as usize].take() {
                self.release(handle.object);
            }
        }
    }

    fn send(
        &mut self,
        cell: Id,
        number: u64,
        [address, bytes]: [u64; 2],
        moved: u64,
        rights: Rights,
    ) -> Result<u64, Error> {
        let own = self.handle(cell, number, Rights::WRITE)?.object;
        let peer = self.endpoint(own)?.peer.ok_or(Error::Closed)?;
        let data = self.copy_in(cell, address, bytes, MAX_MESSAGE)?;
        let handle = match moved {
            0 => None,
            _ => {
                let handle = self.handle(cell, moved, Rights::TRANSFER)?;
                let rights = handle.rights.intersection(rights);
                Some(Handle { rights, ..handle })
            }
        };
        // A channel inside its own queue could never be freed.
        if handle.is_some_and(|handle| handle.object == own || handle.object == peer) {
            return Err(Error::BadArgument);
        }
        let queue = &mut self.endpoint(peer)?.queue;
        if queue.len() >= MAX_QUEUE {
            return Err(Error::Full);
        }
        queue.push_back(Message { data, handle });
        if let Some(handle) = handle {
            self.cell_mut(cell).handles[moved as usize] = None;
            self.log_handle(&self.cell(cell).name, "sends", moved as u32, handle);
        }
        self.signal(peer);
        Ok(0)
    }

    fn receive(
        &mut self,
        cell: Id,
        number: u64,
        address: u64,
        capacity: u64,
        handle_address: u64,
    ) -> Result<u64, Error> {
        let own = self.handle(cell, number, Rights::READ)?.object;
        let endpoint = self.endpoint(own)?;
        let Some(message) = endpoint.queue.pop_front() else {
            return Err(match endpoint.peer {
                Some(_) => Error::Empty,
                None => Error::Closed,
            });
        };
        let delivered = self.deliver(cell, &message, address, capacity, handle_address);
        if delivered.is_err() {
            self.endpoint(own)?.queue.push_front(message);
        }
        delivered
    }

    fn deliver(
        &mut self,
        cell: Id,
        message: &Message,
        address: u64,
        capacity: u64,
        handle_address: u64,
    ) -> Result<u64, Error> {
        let bytes = message.data.len() as u64;
        if bytes > capacity {
            return Err(Error::TooLarge);
        }
        self.copy_out(cell, address, &message.data)?;
        let number = match message.handle {
            Some(handle) => self.insert_handle(cell, handle)?,
            None => 0,
        };
        let written = self.copy_out(cell, handle_address, &number.to_le_bytes());
        if let Some(handle) = message.handle {
            if written.is_ok() {
                self.log_handle(&self.cell(cell).name, "receives", number, handle);
            } else {
                self.cell_mut(cell).handles[number as usize] = None;
            }
        }
        written.map(|()| bytes)
    }

    fn wait(
        &mut self,
        cpu: usize,
        cell: Id,
        address: u64,
        count: u64,
        deadline: u64,
    ) -> Result<u64, Error> {
        let objects = self
            .copy_numbers(cell, address, count, MAX_WAIT)?
            .into_iter()
            .map(|number| Ok(self.handle(cell, number, Rights::READ)?.object))
            .collect::<Result<Vec<Id>, Error>>()?;
        if let Some(index) = objects.iter().position(|&object| self.is_ready(object)) {
            return Ok(index as u64);
        }
        self.check_deadline(deadline)?;
        self.block(cpu, State::Objects(objects, deadline));
        Ok(0)
    }

    fn memory_create(&mut self, cell: Id, bytes: u64, authority: Option<Id>) -> Result<u64, Error> {
        let bytes = bytes
            .checked_next_multiple_of(PAGE)
            .filter(|&bytes| bytes > 0)
            .ok_or(Error::BadArgument)?;
        let charge = self.charge(cell, bytes)?;
        let frames = self.machine.frames_allocate(bytes, authority.is_some());
        let Some(extents) = frames else {
            self.refund(charge);
            return Err(Error::NoMemory);
        };
        if let Some(authority) = authority {
            self.objects[authority].references += 1;
        }
        let is_reached = match self.domain(authority) {
            Some(domain) => self.machine.domain_add(domain, extents[0]),
            None => true,
        };
        let memory = Memory {
            extents,
            bytes,
            caching: Caching::Normal,
            owned: true,
            authority,
            exposed: false,
        };
        let number = self.give_new(cell, Object::Memory(memory), charge)?;
        if !is_reached {
            self.take_back(cell, [number, 0]);
            return Err(Error::NoMemory);
        }
        Ok(number)
    }

    fn memory_map(&mut self, cell: Id, number: u64, writable: bool) -> Result<u64, Error> {
        let needed = if writable {
            Rights::READ.union(Rights::WRITE)
        } else {
            Rights::READ
        };
        let handle = self.handle(cell, number, needed)?;
        self.memory(handle)?;
        let owner = self.cell_mut(cell);
        if owner.mapped.len() >= MAX_MAPPINGS {
            return Err(Error::Limit);
        }
        // Taken out for the call, because memory and space are in the same table.
        let mut space = owner.space.take().expect("a running cell has a space");
        let Object::Memory(memory) = &self.objects[handle.object].object else {
            unreachable!("checked above");
        };
        let address = self.machine.space_map(&mut space, memory, writable);
        let owner = self.cell_mut(cell);
        owner.space = Some(space);
        let address = address.ok_or(Error::NoMemory)?;
        owner.mapped.push(handle.object);
        self.objects[handle.object].references += 1;
        Ok(address)
    }

    fn cell_spawn(&mut self, cell: Id, spawner: u64, address: u64) -> Result<u64, Error> {
        self.authority(cell, spawner, |object| matches!(object, Object::Spawner))?;
        let request = self.copy_in(
            cell,
            address,
            size_of::<SpawnRequest>() as u64,
            size_of::<SpawnRequest>(),
        )?;
        let number = |offset: usize| {
            u64::from_le_bytes(request[offset..offset + 8].try_into().expect("eight bytes"))
        };
        let small = |offset: usize| {
            u32::from_le_bytes(request[offset..offset + 4].try_into().expect("four bytes"))
        };

        let priority = Priority::from_number(small(offset_of!(SpawnRequest, priority)))
            .ok_or(Error::BadArgument)?;
        let name = self.copy_in(
            cell,
            number(offset_of!(SpawnRequest, name)),
            number(offset_of!(SpawnRequest, name_length)),
            MAX_NAME,
        )?;
        let name = String::from_utf8(name)
            .ok()
            .filter(|name| !name.is_empty() && !name.chars().any(char::is_control))
            .ok_or(Error::BadArgument)?;
        let image = small(offset_of!(SpawnRequest, image));
        let image = self.handle(cell, image.into(), Rights::READ)?;
        self.memory(image)?;

        let numbers = self.copy_numbers(
            cell,
            number(offset_of!(SpawnRequest, handles)),
            number(offset_of!(SpawnRequest, handle_count)),
            MAX_HANDLES - 1,
        )?;
        let mut handles = Vec::new();
        for (index, &number) in numbers.iter().enumerate() {
            if numbers[..index].contains(&number) {
                return Err(Error::BadArgument);
            }
            handles.push(self.handle(cell, number, Rights::TRANSFER)?);
        }
        // Keeps a free place for the handle of the new cell in every case.
        let used = self.cell(cell).handles.iter().flatten().count();
        if handles.is_empty() && used >= MAX_HANDLES - 1 {
            return Err(Error::Limit);
        }

        self.objects[image.object].references += 1;
        for number in numbers {
            self.cell_mut(cell).handles[number as usize] = None;
        }
        let limit = number(offset_of!(SpawnRequest, memory_limit));
        let created = self.spawn(&name, image.object, priority as usize, limit, handles);
        self.release(image.object);
        let handle = Handle {
            object: created?,
            rights: Rights::ALL,
        };
        self.insert_handle(cell, handle).map(u64::from)
    }
}
