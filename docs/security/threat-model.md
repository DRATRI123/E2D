# Threat model for R1

R1 is one phone, one owner and no network. The table says what protects the data and what does not.

| Danger | Protection in R1 | What is left |
|---|---|---|
| Phone lost or stolen, screen locked | Database encrypted with SQLCipher. Its random 32-byte key is wrapped by Android Keystore and works only on this phone | A weak phone PIN weakens everything |
| Someone picks up the unlocked phone | App lock: PIN hashed with Argon2id, wait time grows after 5 wrong tries, fingerprint optional, locks after 1 minute away | The lock is off until the owner turns it on. The last screen can be seen in recent apps |
| Another app reads our data | Private app folder. Shared PDFs go through a one-file permission | An app that receives a PDF keeps its copy |
| Data sent out without the owner knowing | No INTERNET permission; Google backup is off | The owner can share a PDF |
| Someone changes an old bill | Database triggers refuse changes; every action has an audit row; `Check my data` compares totals | A person with full control of a rooted phone can still change the file |
| App killed or battery empty while saving | One transaction per action. Tested by failing every write step and by killing the process 12 times | Broken storage hardware. There is no backup until R2 |
| Clock set back to reuse a date or skip the PIN wait | A bill cannot be dated before the last one; negative time counts as zero | A clock set forward gives a wrong bill date |
| Bad text in names, barcodes or bills | SQL values are always bound; lengths are limited; the PDF gets plain text | |
| Harmful dependency | Versions locked; licence check in every build; `cargo xtask licences` refuses unsuitable licences | No outside security review before R8 |
| Secret in the repository | No secrets are needed in R1. The signing key file is ignored by git and CI searches for keys | |

Not covered in R1 because it does not exist yet: server, accounts, sync, payments by gateway, health data.

## Personal data (DPDP)

R1 stores customer names, phones, addresses and GSTINs on the phone only. We receive none of it. The main duties of the law are expected from May 2027; notice, consent, correction and deletion are planned for R4, when data first leaves the phone.
