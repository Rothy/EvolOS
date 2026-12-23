# ADR 0001: Version 0.1 nutzt die UEFI-Firmware für Ein- und Ausgabe

- **Status:** Angenommen, vorläufig
- **Datum:** 2026-12-23

## Kontext

Das erste Arbeitspaket soll auf echten PCs bis zum `ai>`-Prompt booten. USB-Tastaturen brauchen ohne Firmware einen eigenen xHCI- und HID-Treiber. Ohne ihn könnte man auf vielen PCs nichts eingeben.

## Entscheidung

Version 0.1 ist ein UEFI-Programm und ruft `ExitBootServices` noch nicht auf. Bildschirm, Tastatur und Ausschalten laufen über die Firmware.

## Folgen

- Der Bootweg lässt sich früh auf vielen PCs testen.
- Es gibt **noch keinen eigenen Kernel**, keine Zellen und keine Isolation. Phase 1 ist damit nicht abgeschlossen.
- Der eigene Kernel übernimmt später nach `ExitBootServices`. Bis dahin entstehen keine Dienste, die direkt von UEFI abhängen.
