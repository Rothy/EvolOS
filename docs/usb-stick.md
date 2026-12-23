# EvolOS vom USB-Stick starten

Version 0.1 ist eine Vorschau: Sie startet, zeigt die erkannte Hardware und nimmt am `ai>`-Prompt Befehle an. Ein Sprachmodell, eine Installation und Netzwerkfunktionen gibt es noch nicht. EvolOS schreibt nichts auf Festplatten.

## Voraussetzungen

- PC oder Intel-Mac mit 64-Bit-UEFI (kein reines Legacy-BIOS, kein ARM)
- USB-Stick; **beim Formatieren werden alle Daten darauf gelöscht**

## Stick vorbereiten (Windows)

1. EvolOS bauen: `python tools\build.py`
2. Stick einstecken und den Laufwerksbuchstaben genau prüfen.
3. Im Explorer: Rechtsklick auf den Stick → **Formatieren** → Dateisystem **FAT32** → **Starten**.
   Wird FAT32 nicht angeboten, einen Stick mit höchstens 32 GB verwenden.
4. Den Ordner `EFI` aus `dist` auf den Stick kopieren.

Auf dem Stick muss danach genau dieser Pfad existieren:

```text
EFI\BOOT\BOOTX64.EFI
```

Ein Programm wie Rufus ist nicht nötig.

## PC davon starten

1. **BitLocker prüfen:** Ist die Windows-Festplatte verschlüsselt, vor Änderungen im BIOS den Wiederherstellungsschlüssel bereithalten.
2. PC neu starten und das Bootmenü öffnen, je nach Hersteller meist `F12`, `F11`, `F8`, `F9` oder `Esc`. Beim Mac die Taste `Option` halten.
3. **Secure Boot** im BIOS vorübergehend ausschalten, weil EvolOS nicht signiert ist. Danach wieder einschalten.
4. Den Eintrag mit **UEFI** und dem Namen des Sticks auswählen.

Mit `aus` schaltest du den PC aus. Ohne Stick startet er wieder wie gewohnt.

## Wenn es nicht klappt

| Problem | Mögliche Ursache |
|---|---|
| Stick erscheint nicht im Bootmenü | Nicht FAT32, falscher Pfad oder nur Legacy-Modus aktiv |
| Meldung zu Sicherheit oder Signatur | Secure Boot ist noch an |
| Tastatur reagiert nicht | Anderen USB-Anschluss oder kabelgebundene Tastatur probieren; Bluetooth geht nicht |
| `y` und `z` sind vertauscht | Die Firmware nutzt meist das US-Tastaturlayout |

## Ohne Stick testen

Mit installiertem QEMU: `python tests\qemu\boot_test.py`
