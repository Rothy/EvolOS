"""A strong model plays music and removes an AI model, both by their names."""

import json

from fake_models import NAME, ModelServer
from fake_network import FakeNetwork
from music import SECONDS, TONES, MusicStick, install_player, wait_for_tones
from qemu import Guest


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


def choose_by_name(guest: Guest, person, network: MusicNetwork) -> None:
    from boot_test import LIST, REPLY_TIMEOUT, Picture, choose_strong_model

    server, card = network.server, network.music
    choose_strong_model(guest, person, server)
    install_player(guest, person)
    guest.key("esc")
    person.wait_for_chat()
    person.look()

    # All songs have the same tones. Only after the fourth one comes the damaged one.
    server.first = [call("play_song", "4 steps")]
    log = len(guest.output)
    before = len(card.heard()[0])
    person.ask("I feel like the last one of the good ones")
    guest.expect(": Plays", REPLY_TIMEOUT, log)
    wait_for_tones(card, before, TONES, SECONDS + REPLY_TIMEOUT)
    guest.expect("Failed(Unknown)", REPLY_TIMEOUT, log)
    # The model learns in the request that it can do this.
    instructions = server.conversations[-1][0][1]
    assert '"choose"' in instructions and "play_song" in instructions, instructions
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
