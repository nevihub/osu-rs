# osu-rs

An osu!standard practice client ported from osu!lazer. Words for screens and play come from lazer's class names; this file adds the ones osu-rs needs of its own.

## Screens

**Screen**:
One full-window view the player is on: intro, main menu, song select, player loader, player or results. Overlays such as options are not screens.
_Avoid_: page, scene, state

**Screen flow**:
The one owner of which **Screen** is showing and of every **Transition** between screens, including whether the options overlay is open.
_Avoid_: shell, state machine, router

**Transition**:
A move from one **Screen** to another, asked for by an **Intent**: play, retry from results, back, play ended, options opened or closed.
_Avoid_: exit, navigation

**Build**:
What the **Screen flow** asks the window owner to do after a **Transition**: show the loader, load a play, attach it, show the results, pause the play, quit. A call that does not fit the **Screen** on show is refused instead.
_Avoid_: action, command, effect

**Intent**:
A request a **Screen** sends to the **Screen flow**, naming what the player asked for, not which screen comes next.
_Avoid_: command, event, message

**Quick retry**:
Holding the retry key during play: the play restarts in place and the **Screen** does not change, so it is not a **Transition**.
_Avoid_: instant restart (in screen flow talk)
