# Code that is visible in the page tables of every cell. It knows only the
# entry page of its processor: a page that starts with an `EntryPage` structure
# and whose end is the first stack after an interrupt.

.section .entry, "xr"
.balign 4096
.globl evolos_entry_start
evolos_entry_start:

# One 16-byte stub per interrupt vector. These vectors push an error code.
.set vector, 0
.rept 256
    .balign 16
    .if vector == 8 || (vector >= 10 && vector <= 14) || vector == 17 || vector == 21 || vector == 29 || vector == 30
    .else
        push 0
    .endif
    .byte 0x68                  # push vector
    .long vector
    jmp evolos_enter
    .set vector, vector + 1
.endr

evolos_enter:
    push r15
    push r14
    push r13
    push r12
    push r11
    push r10
    push r9
    push r8
    push rbp
    push rdi
    push rsi
    push rdx
    push rcx
    push rbx
    push rax
    cld
    mov rdi, rsp
    mov rax, rsp
    and rax, -4096
    mov rsi, [rax + 16]
    mov rdx, [rax + 24]
    mov rcx, [rax]
    mov cr3, rcx
    mov rsp, [rax + 8]
    # Clears flags a cell could have set, for example the one that weakens SMAP.
    push 2
    popfq
    xor ebp, ebp
    call rdx
    ud2

# rdi: registers to load, on the entry page. rsi: page table of the cell.
.balign 16
.globl evolos_leave
evolos_leave:
    mov rsp, rdi
    mov cr3, rsi
    pop rax
    pop rbx
    pop rcx
    pop rdx
    pop rsi
    pop rdi
    pop rbp
    pop r8
    pop r9
    pop r10
    pop r11
    pop r12
    pop r13
    pop r14
    pop r15
    add rsp, 16
    iretq

# rdi: end of the entry page. Interrupts stay off until `hlt` has begun.
.balign 16
.globl evolos_idle
evolos_idle:
    mov rsp, rdi
1:
    sti
    hlt
    jmp 1b

.balign 4096
.globl evolos_entry_end
evolos_entry_end:
    .byte 0

# Start of the other processors. Copied to a page below 1 MB, whose last
# quarter holds the values that are read here.
.section .text
.globl evolos_wake_start
.globl evolos_wake_end
evolos_wake_start:
.code16
    cli
    cld
    mov ax, cs
    mov ds, ax
    .byte 0x66, 0x0F, 0x01, 0x16, 0x10, 0x0C    # lgdt [0xC10]
    mov eax, 0x20
    mov cr4, eax
    .byte 0x66, 0xA1, 0x00, 0x0C                # mov eax, [0xC00]
    mov cr3, eax
    mov ecx, 0xC0000080
    rdmsr
    or eax, 0x900
    wrmsr
    mov eax, 0x80010033
    mov cr0, eax
    .byte 0x66, 0xFF, 0x2E, 0x20, 0x0C          # jmp far [0xC20]
.balign 16
.globl evolos_wake_long
evolos_wake_long:
.code64
    xor eax, eax
    mov ds, eax
    mov es, eax
    mov ss, eax
    mov fs, eax
    mov gs, eax
    lea rbx, [rip + evolos_wake_start]
    mov rsp, [rbx + 0xC30]
    mov rdi, [rbx + 0xC38]
    mov rsi, [rbx + 0xC40]
    xor ebp, ebp
    call [rbx + 0xC48]
    ud2
evolos_wake_end:
