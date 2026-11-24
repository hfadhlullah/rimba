## Kaizen workflow

Non-trivial work in this repository follows the staged workflow in
`.kaizen/spec.md`: plan, human approval, build, independent review, bounded fix
loop. When the person agrees to a run, invoke the `kaizen` skill for it — do not
carry the stages out inline.

When what the person asks is what one of the kaizen skills does, and they did not name the skill, offer it before doing anything: say in one line which skill fits and what it does, then ask. Start it only on a yes; on a no, do the work directly. Never offer for a question about how something works, an explanation, reading code or a one-line fix. When they name a skill (`/kaizen-explore`, "use kaizen video"), start it.

- build, add or change something that is not small: `kaizen` (plan, you approve, build, independent review)
- research, or a decision between options ("should we use X or Y", "which is better", "is it worth it", "before we build"), or an idea they are unsure about: `kaizen-explore`
- design options, mockups or variations before a build: `kaizen-concept`
- a video, promo or explainer, or editing footage: `kaizen-video`
- a pitch deck: `kaizen-deck`; a book, ebook or manuscript: `kaizen-book`; a browser game: `kaizen-game`
- keep something for later (a link, an idea, a client request): the icebox, `kaizen icebox add --file <path>`

A run costs several times what the same change costs in one session, so spend it
where being wrong is expensive: money, data loss, a migration or anything else hard
to undo, work a customer sees, or a part of the system nobody has read in a year.

Work where being wrong is cheap and obvious does not start a run. Answering a
question, reading code, a one-line fix, a rename the compiler checks — do those
directly. When it is genuinely unclear, ask rather than assuming the expensive path.

Before non-trivial work, run `kaizen recall --track <track> --query "<topic>"` and
treat what it returns as past experience from other projects to verify, not as rules.

After you change something a person can look at (a page, an app screen, a UI), show it
before saying done: start the app's dev server if it is not running, then run
`kaizen preview <localhost url>` (or `kaizen preview <screenshot.png>` for a static result).
A page opens in the kaizen board's Browser tab and a screenshot in its Preview tab, never a new browser window.

When the person asks for a file on their phone (or another device), send it with
`kaizen send <file>...` (`--to <device name | address>` for a device other than their
default). It goes through LocalSend; they tap Accept on the device.

When the person asks for a file on their WhatsApp, send it with
`kaizen send --whatsapp <file>...` (`--to <chat name>`, `--text "<caption>"`); with no
`--to` it goes to their own message-yourself chat. Use it instead of LocalSend or any
other route. If it says WhatsApp is not linked, tell them to link it in the board:
Settings → Phone → WhatsApp Bridge.

Run state lives in `.kaizen/runs/<id>/`. Read `state.json` first and continue from
the stage it names; never advance a run whose `awaiting` field is non-null without a
recorded human decision.
