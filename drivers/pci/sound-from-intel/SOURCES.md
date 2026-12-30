# Sources

A model wrote the program in the workshop of EvolOS from these documents:

- [`sys/dev/sound/pci/hda/hdac_reg.h`](https://github.com/freebsd/freebsd-src/blob/main/sys/dev/sound/pci/hda/hdac_reg.h) of FreeBSD
- [`sys/dev/sound/pci/hda/hdac.c`](https://github.com/freebsd/freebsd-src/blob/main/sys/dev/sound/pci/hda/hdac.c) of FreeBSD, only the first 52 KiB

## How the device works

```
Sources: R=hdac_reg.h, C=hdac.c, S=Intel HDA spec 1.0a, O=own knowledge. "?"=not sure; else sure.
1. DEVICE
8086:a2f0: HD Audio controller of Intel 200-series PCH (C calls it Kaby Lake). Class 040300. S.
It talks over the HDA link to codecs (likely a Realtek analog codec, maybe Intel HDMI) (O?).
No firmware is needed. A tone loops by DMA alone, so 5 ms polling is enough.
2. PREPARE (C: hdac_reset, corb_init, rirb_init; all waits have timeouts)
a. read16 GCAP, read8 VMIN/VMAJ (expect 1.0). All ones or wrong version: return false.
b. ISS=(GCAP>>8)&15, OSS=(GCAP>>12)&15, BSS=(GCAP>>3)&31. Require OSS>0.
c. INTCTL=0. Each stream n<ISS+OSS+BSS: write8 SD(n)+0 = 0; wait until RUN reads 0.
d. CORBCTL=0, RIRBCTL=0; wait until run bits read 0. DPIBLBASE=DPIBUBASE=0.
e. GCTL.CRST=0; poll 0; wait 1 ms; CRST=1; poll 1; wait 2 ms. Leave UNSOL=0.
f. WAKEEN=0, INTCTL=0. STATESTS bit i = codec at address i. Log it.
g. Take 32768 bytes once: CORB +0, RIRB +2048, BDL +4096, audio +8192. Upper addresses = 0.
h. CORBSIZE/RIRBSIZE: check the 256 capability (0x40), write 0x02. Else use a size it reports.
i. CORB base; CORBWP=0; CORBRP=0x8000, poll bit; CORBRP=0, poll 0 (bit may not read back: log).
j. RIRB base; RIRBWP=0x8000; RINTCNT=64; RIRBSTS=0x05.
k. CORBCTL=0x02, RIRBCTL=0x02 (no interrupt enable).
3. DATA
CORB entry, 4 bytes LE: bits31:28 codec, 27:20 node, 19:0 verb and data.
 Long verbs: verb12<<8 | data8. Format and amp verbs: verb4<<16 | data16. Use >>>0.
Send: wp=(wp+1)%256; store entry at CORB+wp*4; CORBWP=wp; one command at a time.
RIRB entry, 8 bytes: u32 response; u32 ex (bits3:0 codec, bit4 unsolicited).
Receive: until RIRBWP==rp: rp=(rp+1)%256; read RIRB+rp*8; skip unsolicited; write RIRBSTS=0x05.
Walk: node 0 param 04 -> function groups; type 1 = audio -> param 04 -> widgets.
Each widget: caps, pin caps, config default, connection list, amp caps. Log them all.
Path: from an output pin follow connection lists (depth<=5) back to an output converter (DAC).
BDL entry, 16 bytes: u32 address low; u32 high=0; u32 length; u32 flags=0 (no IOC).
Audio: s16 LE left, s16 LE right. 1 kHz = 48 frames per period, amplitude about 3000.
Two BDL entries of 9600 bytes each (whole periods), LVI=1, CBL=19200.
Stream (first output, n=ISS): SRST=1, poll 1; SRST=0, poll 0; CBL, LVI, FMT=0x0011, BDPL, BDPU=0;
 write8 +2 = 0x10 (stream tag 1); write8 +3 = 0x1C (clear status).
Codec: power D0 (group and path), wait 10 ms; connection select; unmute path amps at modest gain;
 pin control out (plus HP bit for headphones); EAPD if capable; DAC format 0x0011, stream 0x10.
Then RUN=1. LPIB must move. After 3 s: RUN=0, mute. One output after another, in round().
round() also reads pin sense about twice a second and logs changes.
4. NUMBERS (offsets and bits)
GCAP 0x00 (16), VMIN 0x02, VMAJ 0x03 (8) R
GCTL 0x08 (32), CRST bit0, UNSOL bit8 R
WAKEEN 0x0C, STATESTS 0x0E (16) R
INTCTL 0x20 (32) R
DPIBLBASE 0x70, DPIBUBASE 0x74 R
CORBLBASE 0x40, CORBUBASE 0x44 (32) R
CORBWP 0x48, CORBRP 0x4A (16), CORBRPRST 0x8000 R
CORBCTL 0x4C (8), RUN 0x02; CORBSIZE 0x4E (8) R
RIRBLBASE 0x50, RIRBUBASE 0x54 (32) R
RIRBWP 0x58 (16), reset 0x8000; RINTCNT 0x5A (16) R
RIRBCTL 0x5C, DMAEN 0x02; RIRBSTS 0x5D; RIRBSIZE 0x5E (8) R
SD(n) = 0x80 + n*0x20; CTL +0: SRST 0x01, RUN 0x02 R
SD +2 tag<<4; +3 status; +4 LPIB; +8 CBL R
SD +0x0C LVI (16); +0x12 FMT (16); +0x18 BDPL; +0x1C BDPU R
FMT 48k/16/stereo 0x0011 S
Get parameter verb 0xF00 S
Params: vendor 00, revision 02, node count 04, group type 05 S
Params: widget caps 09, PCM 0A, formats 0B, pin caps 0C, in amp 0D S
Params: connection length 0E, out amp 12 S
Get: conn entry F02, config default F1C, pin sense F09, pin control F07, EAPD F0C, amp 0xB S
Set: conn select 701, power 705, stream 706, pin control 707, EAPD 70C S
Set format verb 0x2, set amp verb 0x3 S
Node count: start bits23:16, count 7:0. Widget type bits23:20: 0 DAC, 2 mixer, 3 selector, 4 pin S
Widget caps: in amp bit1, out amp bit2, amp override bit3, conn list bit8, digital bit9 S
Pin caps: presence bit2, HP bit3, output bit4, EAPD bit16 S
Config: connectivity 31:30 (1=none), device 23:20 (0 line, 1 speaker, 2 HP), colour 15:12 S
Pin control: out 0x40, HP 0x80. Pin sense present bit31. EAPD enable bit1 S
Set amp data: out 15, in 14, left 13, right 12, index 11:8, mute 7, gain 6:0 S
Amp caps: 0 dB step 6:0, steps 14:8, step size 22:16 (0.25 dB units, +1) S
Connection length: long form bit7, count 6:0; short entries 4 per reply, bit7 = range S
5. LEFT OUT
Set config default (71C-71F) and subsystem ID (720-723): overwrite board settings.
Coefficient and processing verbs, vendor widgets: unknown effects, never written.
GPIO, function reset, clock/voltage registers, firmware loading: not written.
Loud output could hurt ears or speakers: low amplitude, gain at most about -20 dB, short tone.
No DMA address outside the taken block; streams stopped before the buffers are changed.
6. UNKNOWN (find by reading and logging)
Codec type and wiring: vendor ID and the widget walk.
Whether the amplifier needs a GPIO: then silence; log GPIO count (param 11) and state, set nothing.
PCI settings (traffic class, clock gating) are unreachable; if no codec answers, log and stop (O?).
HDMI sound may need the graphics side: list it, but play no tone there.
Whether sound is audible: only the owner can tell; LPIB moving shows only that DMA runs.
```

## Numbers without a source

These are in the program, but in none of the documents: `0x0011`, `0xF02`, `0xF07`, `0xF09`, `0xF0C`, `0xF15`, `0xF16`, `0xF17`, `0xF1C`, `0x701`, `0x705`, `0x706`, `0x707`, `0x70C`, `0x3000`.
