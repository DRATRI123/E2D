# Threat model for R3

R3 is still one phone, one owner and no network. The table says what protects the data and what does not.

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
| Health data in prescriptions is seen or misused | Kept in its own table inside the encrypted database, never in the event log or in log files. Every look, print and register is written in a list that nobody can change. Not used for offers | One phone has one user, so everybody who knows the PIN can open it. Separate rights for staff come with R4. Printed bills and exported registers are outside our control |
| Bank statement files | Only the lines are kept. Only the last 4 digits of an account are asked for, never a password. The app has no contact with a bank | The downloaded statement stays in the phone's Downloads until the owner deletes it |
| Photos on bills | Inside the encrypted database, up to 10 for each record, size limited | A photo of a prescription is health data too; the app logs who opens it |
| Files for the GST portals contain names and GSTINs | Made only on request, in the app's private folder until shared | The user uploads them. Shared copies are outside our control |
| Harmful dependency | Versions locked; licence check in every build; `cargo xtask licences` refuses unsuitable licences | No outside security review before R8 |
| Secret in the repository | No secrets are needed. The signing key file is ignored by git and CI searches for keys | |

Not covered because it does not exist yet: server, accounts, sync, payments by gateway, rights for several users.

## Personal data (DPDP)

The app stores names, phones, addresses and GSTINs of customers and suppliers, and with the Pharmacy pack also names of patients and doctors, on the phone only. We receive none of it. The main duties of the law are expected from May 2027; notice, consent, correction and deletion are planned for R4, when data first leaves the phone.
