# ADR 0006: Decisions for R4, server, sync and team

Date: 2026-12-31. Status: accepted.

## Shape

- **The app works without a server.** Nothing is recorded for sending, and nobody is asked for an account, until the owner connects the business.
- **One program and one PostgreSQL database.** `apps/server` is the network door, `crates/storage_pg` the database, `crates/sync` the rules that phone and server share, `crates/client` the phone's side of the network.
- **PostgreSQL keeps businesses apart by itself.** Row-level security is forced, the program works as a role that cannot switch it off, and every transaction names its business. Tests with forged changes prove it. Six tables are needed before the business is known (businesses, logins, sessions, invites, setup codes, version). They hold only ids, names for sign-in and hashes.

## How a change travels

- **Every action becomes one event** with the rows it changed. Triggers of the phone's database collect the rows in the same transaction, so no code can forget to report something.
- **The server puts events in one order per business**, without gaps, and applies each once by its id. Devices ask for everything after the last number they know. The clock of a phone never decides the order. A clock that is wrong by more than 5 minutes is reported.
- **A device sends its own changes first, then reads.** Events are sent in order, in small packs. A cut line at any point only means that the same pack is sent again.
- **A device that starts empty or loads again gets everything**, its own changes too. This happens when the rights of a person change or a new phone joins. Otherwise a device gets its own changes back only when the server did something else with them.
- **A bad event is set aside** and stays visible. Only what depends on it waits.

## Two people change the same thing

| What | Rule |
|---|---|
| Bills, payments, journal, stock movements | Only added, never merged. A mistake is reversed |
| Names, addresses, notes | Field by field. The same field twice: both values are kept and a person chooses |
| Prices, tax rates, credit limits, rights | The server's value stays. The other one is shown as a question |
| Archive | Wins over a change |
| Cancel a bill that another device touched meanwhile | Refused, with the reason |
| Drafts | Belong to one device. Another device takes one over with a button |

**What really happened is never refused.** If two phones sell the last item, both bills stay, the stock goes below zero and a question appears. The same for a bill paid twice, a coupon used twice or a serial number sold twice. Refused are only: unknown sender, broken format, a missing record, a second cancel, a locked period.

**Not allowed is not lost.** A change that the person had no right to make, or that comes from a removed phone, waits for the owner, who accepts or refuses it.

## People and rights

- **Rights are checked in the core of the app and again on the server.** The server works out from the rows what an event needs. It does not believe what the app says about itself.
- **Cost and profit are not sent** to people who may not see them. Their phone sells without knowing the cost; the server works it out and books it. So nothing can be read from the phone's file or the API.
- **An approval belongs to one record and one amount**, is used once, and cannot be given by the person who asks.
- **Nobody can give a right that he or she does not have.** The last owner cannot leave, even when two owners step back at the same time.
- **Everybody marks the own attendance once.** Changing it needs the right to approve.

## Sign-in

- **Join code:** `BOS1|address|certificate fingerprint|code`. The phone trusts exactly the certificate with that fingerprint. So a shop can use its own server without buying a name or a certificate, and nobody in between can listen.
- **Tokens are random, short (15 minutes) and only their hash is stored.** The long one changes at each use. An old one that is used again ends the session.
- **Passwords: Argon2id.** After 5 wrong tries there is a wait that doubles, up to 15 minutes.
- **Only HTTPS**, except on the same computer.
- **A forgotten password:** the owner gives a new invite. For the owner, the person who runs the server sets a new one (`bos-server set-password`).

## Backup

- **The phone locks the backup before it leaves.** The server keeps the newest 3 of each device and cannot open them.
- **A backup holds no keys to the server.** A restored copy is a new device and has to sign in. It keeps its old data aside when it loads the business from the server.
- **If the server is restored from its own backup**, the devices notice and send again what it lost.

## Known limits

- What a lost phone never sent is lost, unless there is a backup of it.
- A changed app can hide that a sale went over the credit limit or below stock at the moment of sale. Stock below zero and a too low price are still found by the server.
- The server has no limit on slow request headers. On the open internet, put a web server such as Caddy or nginx in front of it.
- The line between server and PostgreSQL is not encrypted. Keep both on one computer or in one private network.
