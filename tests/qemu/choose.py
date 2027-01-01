"""A strong model plays music, removes an AI model and opens a device, all by their names."""

import json

from devices import start_paired
from fake_models import NAME, ModelServer
from fake_network import FakeNetwork
from music import SECONDS, TONES, MusicStick, install_player, wait_for_tones
from qemu import Guest

# The chosen button on the page of a device, under "New firmware".
WHEN_I_SAY_SO = (585, 913)


class MusicNetwork(FakeNetwork):
    """With a strong model, built-in sound and a stick with music."""

    def __init__(self, answer: list[str]):
        self.music = MusicStick()
        super().__init__(server=ModelServer(answer), more=self.music.devices())

    def stop(self) -> None:
        super().stop()
        self.music.stop()


def call(what: str, name: str) -> list[str]:
    return [json.dumps({"name": "choose", "arguments": {"what": what, "name": name}})]


def look_up(about: str) -> list[str]:
    return [json.dumps({"name": "more_functions", "arguments": {"about": about}})]


def choose_by_name(guest: Guest, person, network: MusicNetwork) -> None:
    from boot_test import LIST, REPLY_TIMEOUT, Picture, choose_strong_model

    server, card = network.server, network.music
    choose_strong_model(guest, person, server)
    install_player(guest, person)
    guest.key("esc")
    person.wait_for_chat()
    person.look()

    # All songs have the same tones. Only after the fourth one comes the damaged one.
    # The model first looks up how to play one by its name.
    server.first = [look_up("music"), call("play_song", "4 steps")]
    log = len(guest.output)
    before = len(card.heard()[0])
    person.ask("I feel like the last one of the good ones")
    guest.expect(": Plays", REPLY_TIMEOUT, log)
    wait_for_tones(card, before, TONES, SECONDS + REPLY_TIMEOUT)
    guest.expect("Failed(Unknown)", REPLY_TIMEOUT, log)
    *_, asks, answers = server.conversations
    instructions, functions = asks[0][1], answers[-1][1]
    assert "more_functions" in instructions and "play_song" not in instructions, instructions
    assert '"choose"' in functions and "play_song" in functions, functions
    assert [who for who, _ in answers[-2:]] == ["assistant", "user"], answers[-2:]
    assert not person.look().shows_question()

    # A name that is not there does nothing.
    server.first = [call("remove_model", "another-model")]
    lines = person.look().answer_lines()
    person.ask("Away with the other one")
    # With a card open, this line is not seen and the scene fails.
    person.wait("that there is no such model", lambda now: now.answer_lines() == lines + 1)
    assert not person.look().shows_question(), "a card for a model that is not there"

    server.first = [call("remove_model", NAME)] * 2
    for agrees in (False, True):
        person.ask("I do not want you any more")
        person.wait("the card", Picture.shows_question)
        person.look()
        if agrees:
            person.press("shift-tab")
        guest.key("ret")
        if not agrees:
            person.wait_for_chat()
            person.look()
    person.close_setup()
    lines = person.look().answer_lines()
    asked = len(server.conversations)
    person.ask("Hello")
    person.wait("the answer of this PC", lambda now: now.answer_lines() == lines + len(LIST))
    assert len(server.conversations) == asked, "the removed model is not asked any more"
    person.shut_down()


def name_a_device(guest: Guest, person, network: FakeNetwork) -> None:
    start_paired(guest, person, network, lambda *now: open_and_remove(*now[:2], network.server))


def open_and_remove(guest: Guest, person, server: ModelServer) -> None:
    from boot_test import BOOT_TIMEOUT, PINK, Picture, choose_strong_model

    guest.expect("[devices] found 1 devices", BOOT_TIMEOUT)
    choose_strong_model(guest, person, server, is_new=False)
    chat = person.look().header()

    def asks(text: str, what: str) -> None:
        server.first = [look_up("devices"), call(what, "balcony")]
        person.ask(text)

    def shows_page(now: Picture) -> bool:
        return now.color(*WHEN_I_SAY_SO) == PINK

    def back_to_chat(pages: int) -> None:
        for _ in range(pages):
            person.press("esc")
            person.look()
        person.wait("the chat", lambda now: now.header() == chat)

    asks("Where do I see the one outside?", "open_device")
    person.wait("the page of the device", shows_page)
    back_to_chat(2)
    for agrees in (False, True):
        asks("I gave the one outside away", "remove_device")
        person.wait("the question", Picture.shows_question_above_view)
        person.look()
        if agrees:
            person.press("shift-tab")
        guest.key("ret")
        if agrees:
            person.wait("the list", lambda now: not now.shows_question_above_view() and not shows_page(now))
            back_to_chat(1)
        else:
            person.wait("the page as before", shows_page)
            back_to_chat(2)

    # Nobody finds it any more, so the chat stays.
    lines = person.look().answer_lines()
    asks("Where is the one outside?", "open_device")
    person.wait("that it is gone", lambda now: now.answer_lines() == lines + 1)
    assert person.look().header() == chat
    person.shut_down()
