"""What app.py draws and driver.py looks for."""

# Canadian syllabics: one cell wide everywhere, and in no program's output.
BASE, SPAN = 0x1401, 600
START = "\u1690"  # an Ogham letter: the program is up
# None of these letters occurs in the notices tools draw while a link is down.
LETTERS = list("jkwxzJKWXZVQYBGHbv")
# Runes: a clock app.py draws ten times a second when asked (--tick).
TICK, TICKS = 0x16A0, 75
