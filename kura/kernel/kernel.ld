/* Kura カーネルのリンカスクリプト（LR-03）。位置独立（PIE）で 0 番地に置き、ブートローダが乱数で決めた位置へ再配置する。
   コード（RX）・読取専用データ（R）・データ（RW）を別々の 4 KiB 境界のセグメントに分け、W^X にする（SR-04） */
ENTRY(_start)
PHDRS {
    text PT_LOAD FLAGS(5);
    rodata PT_LOAD FLAGS(4);
    data PT_LOAD FLAGS(6);
    dynamic PT_DYNAMIC FLAGS(4);
    property 0x6474e553 FLAGS(4);
}
SECTIONS {
    . = 0;
    .text : ALIGN(4096) {
        *(.text.entry)
        /* KPTI のトランポリン：ユーザの CR3 にも写すので、ほかのコードとページを共有しない */
        . = ALIGN(4096);
        __tramp_text_start = .;
        *(.tramp.text)
        . = ALIGN(4096);
        __tramp_text_end = .;
        *(.text .text.*)
    } :text
    . = ALIGN(4096);
    .rodata : ALIGN(4096) { *(.rodata .rodata.*) } :rodata
    /* 制御フロー保護（SR-05）の性質（IBT）。tools/ibtcheck.py が確かめる */
    .note.gnu.property : { *(.note.gnu.property) } :rodata :property
    .rela.dyn : { *(.rela.dyn) *(.rela.*) } :rodata
    .dynsym : { *(.dynsym) } :rodata
    .dynstr : { *(.dynstr) } :rodata
    .hash : { *(.hash) } :rodata
    .gnu.hash : { *(.gnu.hash) } :rodata
    .dynamic : { *(.dynamic) } :rodata :dynamic
    . = ALIGN(4096);
    .data : ALIGN(4096) { *(.data .data.*) *(.got .got.*) } :data
    .bss : ALIGN(4096) { *(.bss .bss.*) *(COMMON) } :data
    . = ALIGN(4096);
    __kernel_end = .;
    /DISCARD/ : { *(.comment) *(.note .note.gnu.build-id .note.GNU-stack) *(.eh_frame*) *(.interp) }
}
