# ADR 0062: A model builds a driver alone after one yes, and a reviewer comes before the first start

- **Status:** Accepted by the maintainer on 2026-12-28
- **Date:** 2026-12-28
- **Builds on:** [ADR 0033](0033-drivers-built-on-evolos.md), [ADR 0035](0035-workshop-for-drivers.md), [ADR 0038](0038-shared-drivers.md)
- **Replaces:** "Without a source there is no driver" in ADR 0033, the limit to files of FreeBSD or one file of the person in ADR 0035, the approval of each step and the person as the second source there, and "Sources must be there" in ADR 0038

## Context

The workshop only worked from a document. If the model knew no file of FreeBSD for a device and the person had no document, there was no way on. The maintainer met this with the Bluetooth device of a real PC:

> "Was soll der Quatsch mit der Einschränkung auf eine Quelle und sonst kann er nichts tun? Hab ich nun eine KI oder einen menschen der nur kopieren kann? […] Und wenn da so gefährlich ist, dann baue für diese Dinge einen reviewer, der dann erstmal noch laufen muss."

In English: a strong model should build from what it knows, and if that is dangerous, a reviewer has to run first.

The documents had two tasks. They made a program better, and they kept numbers that a model made up away from the device. The first is a help and no condition. For the second there is a better way, because a number can be in a document and still be harmful.

On the same day, the maintainer tried a webcam and gave up between the pages, which asked for a click after each step:

> "Der Prozess mit einer Webcam C525 ist wirklich unklar und holprig, ich muss die ganze zeit auf etwas klicken ohne dass ich wirklich verstehe warum. Das ist nicht ai centric, sondern ein unnützt aufgeblähtes klassisches Ding."

> "Den describe Text solltest Du auch nicht mir zeigen sondern einem extra reviewer Agent hierzu. Den User kannst Du maximal fragen: hey ich vermute das ist eine Webcam und mit ihr solltest Du audio und video aufnehmen können, korrekt? und dan ja button oder textfeld."

In English: the clicks explain nothing and are not AI-centric. A technical description belongs to a reviewer. A person gets one question at most, with a button for yes or a text field.

## Decision

**The person answers one question.** The model says what it thinks the device is and what a driver will make possible. The person says yes or writes what is wrong or missing. With it, they agree to the whole way up to the driver that runs. The page says before how many questions the model gets for it, and that a wrong order can damage the device.

**After that, the model works alone.** It looks for files of FreeBSD, describes the device, writes the program, corrects it and starts it. The person can leave the page, and EvolOS tells them when it needs them. That is when the driver runs, because only a person can say whether the device does what it should. If not, they can write what is wrong, and the model goes on. Everything the models wrote is behind **Show the work**.

**What cannot work ends at once.** The model knows what a driver in EvolOS can do today and what it cannot, such as the picture of most webcams. If nothing useful is possible, it says so instead of asking its question.

**Nobody has to bring a document.** The model works from what it knows about the device, its chip family and its standards. If it knows files of FreeBSD, EvolOS loads them, and they come first. If not, the way goes on. A file of the person on the stick, as ADR 0035 had it, is gone, because the maintainer had none and did not understand what the page wanted: "Lass das weg ich habe keine Dokumente."

**The model says how sure it is.** The description names where each number comes from and what the model does not know. The rules ask it to read an uncertain value from the device before the program relies on it, and never to send a request that changes something if its effect is not known.

**A reviewer reads the description and each program.** It is a model with a question of its own, without the conversation in which the text was written. Its last line is `PASS` or `FAIL`.

- **The description** is reviewed once: the right device, right numbers, and no step that harms it. After `FAIL`, the model writes a second one.
- **The program** is reviewed in each version, after EvolOS checked that it can run it. The reviewer looks for harm that stays, harm to others, wrong requests, and mistakes that surely keep it from working. After `PASS`, the driver starts. After `FAIL`, the model corrects it, and the new version is reviewed again.
- **Without a clear answer,** the work stops, and the person can let it go on with a new review. There is no button that skips it.

**The work ends by itself.** After a yes, the model corrects a program three times at most. That makes 13 questions at the very most and 5 if nothing goes wrong. Then only the person can allow more.

**Closing the page does not end the driver on trial.** The person needs to look at the device and not at the page. A yes counts for one device and is gone when the chat starts anew.

**The locks stay.** The USB cell still refuses requests that change the setup of a device or load new firmware. The reviewer comes in addition, for what no lock can know.

**A shared driver says how it was made.** Its `SOURCES.md` lists the documents or says that the model worked from what it knows, without documents. A person reads it before it is merged.

## Alternatives

- **Another model as the reviewer.** Two models make different mistakes. But the second one may be weaker, and each wrong objection costs a correction. Whoever has two strong models can choose the other one before the review. A setting for it can follow.
- **A button to try the program anyway.** It would turn the reviewer into advice. Whoever disagrees with it can write to the model or begin again.
- **The description for the person as a second source,** as ADR 0035 wanted. Whoever can judge it finds it behind **Show the work**. All others would only click it away.
- **Documents from more places,** such as a search in the internet. This helps and stays possible, but it does not solve the problem for a device without any.

## Consequences

- Each version costs two questions instead of one.
- The reviewer is a model too and can overlook something. The page says that a wrong order can damage the device.
- EvolOS cannot list numbers without a source if there is no file to compare them with.
- The rules for [drivers in this repository](../../drivers/README.md) do not change. A constant without a source still counts as a guess there.
- The test in QEMU uses answers that we wrote, with a mistake that the model has to correct.
- On 2026-12-28 we tried `sonnet-5-6` through Foundry. For a card reader it went the whole way alone, with 6 questions in two and a half minutes, about 43,000 tokens and no correction. Its program then worked with the card reader of QEMU, after we changed the number of the device and its endpoints to those of QEMU. For the webcam it needed one question to say that EvolOS cannot receive its picture yet.
- Nobody has tried a driver from the workshop with a real device yet.
