; Starfall | original DMG homebrew, MIT. Catch falling stars with the boat.
SECTION "Variables", WRAM0[$c000]
playing: db
boat: db
starX: db
starY: db
lives: db
tens: db
ones: db
seed: db

SECTION "Entry", ROM0[$100]
    nop
    jp init
    ds $150-@, 0
SECTION "Program", ROM0[$150]
init:
    di
    ld sp,$fffe
    ld a,$80
    ldh [$26],a
    ld a,$77
    ldh [$24],a
    ld a,$33
    ldh [$25],a
    ld a,$e4
    ldh [$47],a
    ld a,$e0
    ldh [$48],a
    call vblank
    xor a
    ldh [$40],a
    ld hl,objects
    ld de,$8000
    ld bc,13*16
    call copy
title:
    xor a
    ldh [$40],a
    ld [playing],a
    ld hl,$fe00
    ld b,160
.clear
    ld [hli],a
    dec b
    jr nz,.clear
    ld hl,land
    call paint
.wait
    call vblank
    ld a,$10
    ldh [$00],a
    ldh a,[$00]
    ldh a,[$00]
    ldh a,[$00]
    and 9
    cp 9
    jr z,.wait
    ldh a,[$04]
    ld [seed],a
    xor a
    ldh [$40],a
    ld [ones],a
    ld [tens],a
    ld a,1
    ld [playing],a
    ld a,3
    ld [lives],a
    ld a,80
    ld [boat],a
    ld a,84
    ld [starX],a
    ld a,28
    ld [starY],a
    ld hl,playfield
    call paint
    ld a,$50
    call chime
loop:
    call vblank
    ld a,$20
    ldh [$00],a
    ldh a,[$00]
    ldh a,[$00]
    ldh a,[$00]
    ld b,a
    ld a,[boat]
    bit 0,b
    jr nz,.left
    cp 152
    jr nc,.left
    add 2
.left
    bit 1,b
    jr nz,.move
    cp 10
    jr c,.move
    sub 2
.move
    ld [boat],a
    ld b,a
    ld hl,starY
    inc [hl]
    ld a,[tens]
    and a
    jr z,.check
    inc [hl]
.check
    ld a,[hl]
    cp 137
    jr c,.draw
    ld a,[starX]
    sub b
    add 7
    cp 23
    jr nc,.miss
    ld a,$ce
    call chime
    ld hl,ones
    inc [hl]
    ld a,[hl]
    cp 10
    jr nz,.next
    xor a
    ld [hl],a
    dec hl
    inc [hl]
    ld a,[hl]
    cp 10
    jr nz,.next
    ld [hl],0
    jr .next
.miss
    ld a,$18
    call chime
    ld hl,lives
    dec [hl]
    jp z,title
.next
    ld a,26
    ld [starY],a
    ld a,[seed]
    ld b,a
    add a
    add a
    add b
    add 37
    ld [seed],a
    cp 152
    jr c,.inRange
    sub 152
.inRange
    add 8
    ld [starX],a
.draw
    ld hl,$fe00
    ld a,[boat]
    ld c,a
    ld b,142
    xor a
    call sprite
    ld a,c
    add 8
    ld c,a
    ld a,1
    call sprite
    ld a,[starX]
    ld c,a
    ld a,[starY]
    ld b,a
    ld a,2
    call sprite
    ld bc,$1510
    ld a,[tens]
    add 3
    call sprite
    ld c,24
    ld a,[ones]
    add 3
    call sprite
    ld c,130
    ld d,0
.hearts
    ld a,[lives]
    cp d
    ld b,21
    jr c,.hide
    jr nz,.show
.hide
    ld b,0
.show
    ld a,2
    call sprite
    ld a,c
    add 10
    ld c,a
    inc d
    ld a,d
    cp 3
    jr nz,.hearts
    jp loop
sprite:
    ld [hl],b
    inc hl
    ld [hl],c
    inc hl
    ld [hli],a
    xor a
    ld [hli],a
    ret
chime:
    ld b,a
    ld a,$80
    ldh [$16],a
    ld a,$92
    ldh [$17],a
    ld a,b
    ldh [$18],a
    ld a,$87
    ldh [$19],a
    ret
vblank:
    ldh a,[$44]
    cp 144
    jr nc,vblank
.again
    ldh a,[$44]
    cp 144
    jr c,.again
    ret
paint:
    ld de,$8800
    ld bc,4096
    call copy
    ld de,$9800
    ld bc,576
    call copy
    ld a,$83
    ldh [$40],a
    ret
copy:
    ld a,[hli]
    ld [de],a
    inc de
    dec bc
    ld a,b
    or c
    jr nz,copy
    ret
land: INCBIN "land.2bpp"
    INCBIN "title.map"
playfield: INCBIN "play.2bpp"
    INCBIN "play.map"
objects: INCBIN "obj.2bpp"
