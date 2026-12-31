# Threat model for R2

R2 is one phone, one owner and no network. The table says what protects the data and what does not.

| Danger | Protection | What is left |
|---|---|---|
| Phone lost or stolen, screen locked | Database encrypted with SQLCipher. Its random 32-byte key is wrapped by Android Keystore and works only on this phone | A weak phone PIN weakens everything |
| Someone picks up the unlocked phone | App lock: PIN hashed with Argon2id, wait time grows after 5 wrong tries, fingerprint optional, locks after 1 minute away | The lock is off until the owner turns it on. The last screen can be seen in recent apps |
| Phone broken or lost: data gone | Encrypted backup to a folder or file, checked after writing; restore tested in every build; Home warns when the backup is old | The owner must choose a folder outside the phone. A folder on the same phone is lost with it |
| Someone finds a backup file | Whole file encrypted. The password goes through Argon2id with 64 MB; the recovery key has 160 random bits | A weak password can be guessed. The app asks for 8 characters or more |
| Password forgotten | Recovery key, shown once | Without both, the file cannot be opened by anyone |
| Damaged or harmful backup, Excel or CSV file | A restore reads into a separate file and checks it before the swap. Import has size limits, checks each row and can be undone | |
| Formula hidden in a name runs in Excel | Cells that start with `=`, `+`, `-`, `@` are made harmless in every export | |
| Exported lists lie around | They stay in the app's private folder until shared. The screen says that the Excel file is not encrypted | Shared copies are outside our control |
| Customer shows a false "paid" screen | The app says that a scanned code is not proof, and a bill becomes paid only when the shop writes it down | The person at the counter must look in the bank app |
| Card number typed in a reference or note | Numbers that look like a card number are refused | |
| Another app reads our data | Private app folder. Shared PDFs go through a one-file permission | An app that receives a PDF keeps its copy |
| Data sent out without the owner knowing | No INTERNET permission; Google backup is off | The owner can share a PDF |
| Someone changes an old bill | Database triggers refuse changes; every action has an audit row; `Check my data` compares totals | A person with full control of a rooted phone can still change the file |
| App killed or battery empty while saving | One transaction per action. Tested by failing every write step and by killing the process 12 times | Broken storage hardware: use the daily backup |
| Clock set back to reuse a date or skip the PIN wait | A bill cannot be dated before the last one; negative time counts as zero | A clock set forward gives a wrong bill date |
| Bad text in names, barcodes or bills | SQL values are always bound; lengths are limited; the PDF gets plain text | |
| Harmful dependency | Versions locked; licence check in every build; `cargo xtask licences` refuses unsuitable licences | No outside security review before R8 |
| Secret in the repository | No secrets are needed. The signing key file is ignored by git and CI searches for keys | |

Not covered because it does not exist yet: server, accounts, sync, payments by gateway, health data.

## Personal data (DPDP)

The app stores customer names, phones, addresses and GSTINs on the phone only. We receive none of it. The main duties of the law are expected from May 2027; notice, consent, correction and deletion are planned for R4, when data first leaves the phone.
