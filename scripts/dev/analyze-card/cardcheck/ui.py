"""Talking to the user, and what Ctrl-C does at each moment."""

import contextlib
import select
import signal
import sys
import termios
import textwrap

from . import rules


class Cancelled(Exception):
    """The user pressed Ctrl-C, or the terminal went away."""


class Interrupts:
    """Ctrl-C raises Cancelled, except while a disk command is running (it
    waits for it) and while the card is being closed (it is not obeyed)."""

    # SIGQUIT is Ctrl-\, which would end the program with the card mounted.
    SIGNALS = (signal.SIGINT, signal.SIGTERM, signal.SIGHUP, signal.SIGQUIT)

    def __init__(self):
        self.holding = 0
        self.closing = False
        self.pending = False
        for number in self.SIGNALS:
            signal.signal(number, self.arrived)
        # Ctrl-Z would leave the card mounted with nobody looking after it.
        signal.signal(signal.SIGTSTP, signal.SIG_IGN)

    def arrived(self, *_):
        if self.closing:
            say("Espera, por favor: estoy cerrando la tarjeta. No la saques todavía.")
        elif self.holding:
            self.pending = True
            say("Un momento: termino este paso y lo cierro todo.")
        else:
            self.closing = True
            raise Cancelled

    @contextlib.contextmanager
    def hold(self):
        self.holding += 1
        try:
            yield
        finally:
            self.holding -= 1
        if self.pending and not self.holding and not self.closing:
            self.pending = False
            self.closing = True
            raise Cancelled

    def shield(self):
        self.closing = True
        self.pending = False

    def lift(self):
        self.closing = False


def say(text=""):
    lines = []
    for paragraph in text.split("\n"):
        indent = " " * (len(paragraph) - len(paragraph.lstrip()))
        lines += textwrap.wrap(paragraph, 78, subsequent_indent=indent, break_long_words=False,
                               break_on_hyphens=False) or [""]
    try:
        print("\n".join(lines), flush=True)
    except (OSError, ValueError):
        pass


def title(text):
    say()
    say("=== %s ===" % text)
    say()


def read_answer(prompt):
    try:
        if sys.stdin.isatty():
            # What was typed while waiting is not an answer to this question.
            termios.tcflush(sys.stdin, termios.TCIFLUSH)
        print(prompt, end="", flush=True)
        line = sys.stdin.readline()
    except (OSError, ValueError, UnicodeDecodeError, termios.error):
        raise Cancelled
    if not line:
        raise Cancelled
    return line.strip()


def yes_no(question):
    say(question)
    while True:
        answer = read_answer("Escribe s (sí) o n (no) y pulsa Intro: ").lower()
        if answer in ("s", "si", "sí"):
            return True
        if answer in ("n", "no"):
            return False
        say("No te he entendido.")


def choose(question, options):
    say(question)
    for number, option in enumerate(options, 1):
        say("  %d. %s" % (number, option))
    while True:
        answer = read_answer("Escribe el número y pulsa Intro: ")
        if answer.isascii() and answer.isdigit() and 1 <= int(answer) <= len(options):
            return options[int(answer) - 1]
        say("Tiene que ser un número del 1 al %d." % len(options))


def free_text(question):
    say(question)
    answer = rules.printable(read_answer("Escríbelo y pulsa Intro (o solo Intro para saltarlo): "))
    return rules.without_serials(answer)[:120] or "sin respuesta"


def enter(text):
    read_answer(text + "\nPulsa Intro cuando esté: ")


def readable(pipe, seconds):
    return bool(select.select([pipe], [], [], seconds)[0])
