# Phone test for R2

For the owner. Write **yes** or **no** after each line. Send back the "no" lines with a screenshot, the phone model and the Android version.

There are three parts: A (15 minutes), B (backup, 10 minutes) and C (7 days in the shop). **Do B before C.**

## Install

1. Copy `businessos-arm64-v8a-release.apk` to the phone and open it. Allow "install unknown apps" for this one time.
2. If the R1 test app is installed, open the new file over it. Your data stays. If Android says "App not installed", the old one has another key: make a backup first if you need the data, then remove it.
3. Turn **airplane mode on** for part A.

## A. All functions (15 minutes)

| # | Do this | You must see |
|---|---|---|
| 1 | First start: shop name, "Regular GST", your state, Start | Home with ₹0 |
| 2 | Add product "Triphala Churna", second name "त्रिफला चूर्ण", price 105 with GST, medicine 5%, stock 20 | The keyboard never hides the field you type in |
| 3 | Customers → add "Ramesh" with a phone number | He is in the list |
| 4 | More → Bank and UPI → your own UPI ID → Save | |
| 5 | New bill → Ramesh → Triphala two times → Not paid yet → Save | ₹210.00, CGST ₹5.00, SGST ₹5.00 |
| 6 | Show UPI code → scan it with **another** phone. Do not pay | Your name and ₹210 |
| 7 | Take payment ₹60 cash. Show UPI code again and scan | Now ₹150 |
| 8 | See the bill → Print | Android's print screen opens. Print on paper if you have a printer |
| 9 | Share → picture → WhatsApp to yourself | The picture can be read |
| 10 | On this bill: Return or correct → 1 piece comes back, with a reason | A credit note number with "C". "₹45.00 left" on the bill. Stock 19 |
| 11 | Bills → Quotations → the Quotation button. Then Make: Delivery Challan, then Make: Tax Invoice | Each shows the other under "Linked documents" |
| 12 | Customer Ramesh → Receive payment → more than he owes → Save | The rest is his advance |
| 13 | New bill for Ramesh | The advance can be used |
| 14 | Expenses → Rent 500 cash | Home and "Day summary" show it |
| 15 | Reports → Sales register → Export → Excel. Open the file | The same numbers as in the app |
| 16 | More → Import from Excel → choose a list of products | Wrong rows are shown **before** anything is saved |
| 17 | More → Bill design: your logo, a colour, 80 mm. "Save and see on the last bill" | Logo and signature come on **new** bills |
| 18 | Bluetooth receipt printer: More → Receipt printer → test print, then print a bill | Hindi letters are right, nothing is cut off |
| 19 | Barcode scan, fingerprint, largest phone letters, dark colours, हिन्दी | All can be read and used |
| 20 | More → Check my data | "All right" |

## B. Backup (10 minutes)

| # | Do this | You must see |
|---|---|---|
| 1 | More → Backup → choose a password | A recovery key. **Write it on paper.** Without the password and the key nobody can open the backup, not even we |
| 2 | Choose a folder: memory card, USB drive or a folder that goes to your cloud. Then Back up now | "Last backup" with the time |
| 3 | On a **second phone**, or after removing the app: install, then Restore from a backup file on the first screen | The same bills, stock and dues |
| 4 | Make a bill there | It has a new series, for example `B1/…`. This is right: no number is used twice |
| 5 | Try a wrong password | It is refused and your present data stays |

## C. Seven days in the shop

This is the finish line of R2: **you bill a real shop for 7 days and the daily totals match a manual count.**

- Keep your present billing method also, for all 7 days. The app is still a test app.
- Let your accountant look at one tax invoice, one credit note and one challan before the first day.
- Each evening: count the cash and your UPI and bank receipts. Compare with Reports → Day summary → Today. Make a backup.

| Day | Bills on paper | Bills in app | Sales on paper | Sales in app | Cash counted | Cash in app | Backup made |
|---|---|---|---|---|---|---|---|
| 1 | | | | | | | |
| 2 | | | | | | | |
| 3 | | | | | | | |
| 4 | | | | | | | |
| 5 | | | | | | | |
| 6 | | | | | | | |
| 7 | | | | | | | |

If a day does not match, send that line and the exported "Day summary". Please remove customer names first.

---

# R2 की जाँच (हिन्दी)

*(Hindi text: needs human review.)*

1. APK खोलकर इंस्टॉल करें। पुराना टेस्ट ऐप हो तो उसी के ऊपर इंस्टॉल करें।
2. दुकान, सामान (त्रिफला चूर्ण, ₹105, 5%, स्टॉक 20) और ग्राहक रमेश जोड़ें।
3. नया बिल: 2 नग, "पैसा बाकी"। कुल ₹210.00, CGST ₹5.00, SGST ₹5.00।
4. ₹60 नकद लें। UPI कोड दूसरे फ़ोन से स्कैन करें: ₹150 दिखना चाहिए। पैसा न भेजें।
5. 1 नग वापस लें। बिल पर ₹45.00 बाकी दिखना चाहिए।
6. कोटेशन से चालान और चालान से बिल बनाएँ।
7. खर्च, रिपोर्ट, Excel, लोगो और रसीद प्रिंटर देखें।
8. बैकअप का पासवर्ड रखें और **रिकवरी कुंजी कागज़ पर लिखें**। दूसरे फ़ोन पर बैकअप वापस लाकर देखें।
9. 7 दिन तक दुकान के बिल ऐप में भी बनाएँ। हर शाम गिनती को "दिन का सार" से मिलाएँ। अपना पुराना तरीका भी चालू रखें।
