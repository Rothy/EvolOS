/* Where the bootloader copies the program, see SOURCES.md. */
ENTRY(_start)

SECTIONS
{
    . = 0x80008000;
    .text : { KEEP(*(.text.start)) *(.text .text.*) }
    .rodata : ALIGN(4) { *(.rodata .rodata.*) }
    .data : ALIGN(4) { *(.data .data.*) }
    .bss (NOLOAD) : ALIGN(8) {
        bss_start = .;
        *(.bss .bss.* COMMON)
        . = ALIGN(8);
        bss_end = .;
    }
    .stack (NOLOAD) : ALIGN(8) {
        . += 64K;
        stack_end = .;
    }
    /DISCARD/ : { *(.ARM.exidx .ARM.exidx.* .ARM.extab.*) }
}
