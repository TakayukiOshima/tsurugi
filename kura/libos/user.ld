/* Kura のユーザプログラムのリンカスクリプト。コード（RX）・読取専用（R）・データ（RW）を別ページに分ける（W^X） */
ENTRY(_start)
PHDRS {
    text PT_LOAD FLAGS(5);
    rodata PT_LOAD FLAGS(4);
    data PT_LOAD FLAGS(6);
    property 0x6474e553 FLAGS(4);
}
SECTIONS {
    . = 0x400000;
    .text : ALIGN(4096) { *(.text .text.*) } :text
    . = ALIGN(4096);
    .rodata : ALIGN(4096) { *(.rodata .rodata.*) } :rodata
    /* 制御フロー保護（SR-05）の性質（IBT）。読み込む側（root task・kura_rt）がこれを見てスレッドの IBT を有効にする */
    .note.gnu.property : { *(.note.gnu.property) } :rodata :property
    . = ALIGN(4096);
    .data : ALIGN(4096) { *(.data .data.*) *(.got .got.*) } :data
    .bss : ALIGN(16) { *(.bss .bss.*) *(COMMON) } :data
    /DISCARD/ : { *(.comment) *(.note .note.gnu.build-id .note.GNU-stack) *(.eh_frame*) *(.dynamic) *(.dynsym) *(.dynstr) *(.hash) *(.gnu.hash) *(.interp) *(.rela.*) }
}
