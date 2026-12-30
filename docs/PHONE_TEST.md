# 10-minute phone test for R1

For the owner. Please use a normal phone, best one with 3 or 4 GB RAM. Write **yes** or **no** after each line. Send back the "no" lines with a screenshot, the phone model and the Android version.

> This is a test app. It has **no backup yet**. Do not use it for real shop bills. Keep your present billing method.

## Install (1 minute)

1. Copy `businessos-arm64-v8a-release.apk` to the phone and open it. Android asks to allow "install unknown apps". Allow it for this one time.
2. The app name is BusinessOS. Turn **airplane mode on** and keep it on for the whole test.

## First bill (4 minutes)

| # | Do this | You must see |
|---|---|---|
| 1 | Open the app. Type your shop name. Choose "Regular GST" and your state. Press Start | Home opens, sales are ₹0 |
| 2 | Add product: "Triphala Churna", second name "त्रिफला चूर्ण" (use your Hindi keyboard), price 105, GST includes on, medicine 5%, stock 10. Save | The field you type in is never hidden by the keyboard |
| 3 | Customers → add "Ramesh", phone 9876543210. Save | Ramesh is in the list |
| 4 | New bill → choose Ramesh → Add items → tap Triphala **two times** → Done | Total ₹210.00, CGST ₹5.00, SGST ₹5.00 |
| 5 | Choose "Not paid yet" → Save bill | "Bill saved" and a number like `A1/26-27/00001` |
| 6 | Take payment → 100, UPI → Save | "₹110.00 left" |
| 7 | Take payment → the rest, Cash → Save | "Paid" |
| 8 | Products | Triphala shows 8 |
| 9 | Bills → open the bill → Share PDF → send it to yourself or save it | The PDF opens and the numbers are right |
| 10 | Close the app fully (swipe it away). Open it again | The bill, the stock and Ramesh are still there |

## Hindi, colours, big letters (2 minutes)

| # | Do this | You must see |
|---|---|---|
| 11 | More → App language → हिन्दी | Everything is Hindi. Please note wrong or strange words |
| 12 | More → bill language → both. Open the bill → "See the bill" | Hindi letters are joined correctly |
| 13 | Phone settings → largest font. Open New bill | You can still read and press everything |
| 14 | More → colours → dark | All text can be read |

## Things that need a real phone (3 minutes)

| # | Do this | You must see |
|---|---|---|
| 15 | Add product → barcode picture → allow the camera → scan any product | The number is filled in |
| 16 | More → App lock → set a PIN → turn fingerprint on. Close and open the app | It asks for finger or PIN |
| 17 | Wait 1 minute in another app, come back | It asks again |
| 18 | If you have a Bluetooth receipt printer: pair it, then More → Test print | One English line, one Hindi line, `12,34,567.89` |
| 19 | Turn on TalkBack, open "Add customer", swipe through | Each field is read with its name |
| 20 | More → Check my data | "All right" |

Thank you. Until these lines are "yes" on a real phone, the features stay at **Testing** in `docs/STATUS.md`.

---

# R1 की 10 मिनट की जाँच (हिन्दी)

*(Hindi text: needs human review.)*

> यह टेस्ट ऐप है। अभी **बैकअप नहीं है**। असली बिल इसमें न बनाएँ।

1. APK फ़ोन में खोलकर इंस्टॉल करें। **एयरप्लेन मोड चालू** रखें।
2. दुकान का नाम, "सामान्य GST" और राज्य भरें → शुरू करें।
3. सामान जोड़ें: त्रिफला चूर्ण, दाम 105, GST शामिल, 5%, स्टॉक 10।
4. ग्राहक जोड़ें: रमेश।
5. नया बिल → रमेश → त्रिफला दो बार दबाएँ। कुल ₹210.00, CGST ₹5.00, SGST ₹5.00 दिखना चाहिए।
6. "पैसा बाकी" चुनकर बिल सेव करें। फिर ₹100 UPI से और बाकी नकद लें। "भुगतान हुआ" दिखना चाहिए।
7. सामान में 8 बचना चाहिए। PDF भेजकर देखें।
8. ऐप पूरी तरह बंद करके खोलें। सब कुछ वैसा ही होना चाहिए।
9. बड़ा फ़ॉन्ट, गहरा रंग, बारकोड, PIN, फ़िंगरप्रिंट और टेस्ट प्रिंट देखें।
10. "मेरा डेटा जाँचें" में "सब ठीक" दिखना चाहिए।
