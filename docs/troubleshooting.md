# Troubleshooting

**An agent or server isn't found.** Models & agents → the card shows where the app looked. Give the full path to the
program under *Installed elsewhere?*, or put its folder on your PATH and restart the app. For servers, start them
first: the app never starts servers. Then *Detect again*.

**A server runs on another port or computer.** Set its *Address* on its card, or *Link another server*.

**The agent opens but does nothing / says the flag is unknown.** The tool changed its command line. Models & agents →
*Edit adapter*, fix the `[launch]` lines (check `<tool> --help`), save. Please report it so the built-in adapter gets
fixed. Adapters marked *unverified flags* have not been checked yet.

**"Paid" warning or the dispatch is blocked.** The tool has an API key or setting that switches it from your plan to
per-token billing (the message says which). Remove the key (or log in with your plan in the tool), or change
Settings → Money if paying is what you want.

**Nothing happens after dispatching to a team with a head.** Workers start only after the head posts `ready`. The
board header shows the plan's state. Keep the app running, or run `acb advance` in the project folder later.

**A board shows "paused".** A vote tied or had nobody else to vote. Decide it under *Needs you*.

**Terminal tab text looks wrong.** Settings → Terminals → use your OS terminal instead, and tell us which tool and OS.

**Windows says "unknown publisher" / macOS says "can't be opened".** Builds are not code-signed yet. Windows: *More
info* → *Run anyway*. macOS: right-click the app → *Open*.

**Start over.** Close the app and delete the config folder (Settings → Files shows it). Boards are untouched.

**Logs.** Run `acb doctor` in a terminal: it checks the setup and says how to fix what's missing.
