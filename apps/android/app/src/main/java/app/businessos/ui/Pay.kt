package app.businessos.ui

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Column
import androidx.compose.material3.Card
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardCapitalization
import app.businessos.AppState
import app.businessos.R
import app.businessos.device.language
import uniffi.bos_core.Choice
import uniffi.bos_core.PaymentInput

/** Payment methods in the order shown, with the codes that the core knows. */
enum class Method(val code: String, @StringRes val label: Int) {
    Cash("cash", R.string.cash),
    Upi("upi", R.string.upi),
    Card("card", R.string.card),
    Bank("bank", R.string.bank),
    Cheque("cheque", R.string.cheque),
}

@Composable
fun methodName(code: String) = Method.entries.find { it.code == code }?.let { stringResource(it.label) } ?: code

/** A payment being typed. */
data class Pay(val amount: String = "", val method: Method = Method.Cash, val reference: String = "", val id: String = "", val chequeDate: String? = null, val account: String? = null)

private val PaySaver = listSaver<MutableState<Pay>, String?>(
    { listOf(it.value.amount, it.value.method.name, it.value.reference, it.value.id, it.value.chequeDate, it.value.account) },
    { mutableStateOf(Pay(it[0]!!, Method.valueOf(it[1]!!), it[2]!!, it[3]!!, it[4], it[5])) },
)

@Composable
fun rememberPay(paise: Long): MutableState<Pay> =
    rememberSaveable(saver = PaySaver) { mutableStateOf(Pay(plain(paise, 2))) }

@Composable
fun PayFields(pay: MutableState<Pay>, amount: String? = stringResource(R.string.amount)) {
    val p = pay.value
    if (amount != null) MoneyField(p.amount, { pay.value = p.copy(amount = it) }, amount)
    MethodChips(p.method) { pay.value = p.copy(method = it ?: p.method) }
    if (p.method != Method.Cash) ReferenceField(p.reference) { pay.value = p.copy(reference = it) }
    if (p.method == Method.Cheque) DateField(stringResource(R.string.cheque_date), p.chequeDate, stringResource(R.string.empty_is_today), canClear = true) { pay.value = p.copy(chequeDate = it) }
    if (p.method == Method.Upi || p.method == Method.Bank || p.method == Method.Card) AccountChoice(p.account) { pay.value = p.copy(account = it) }
}

/** Shown only when the owner has more bank accounts than the usual one. */
@Composable
private fun AccountChoice(chosen: String?, onPick: (String?) -> Unit) {
    val lang = language()
    val state by rememberLoad(lang) { read { accounts(lang).filter { it.money && !it.builtIn } } }
    val own = (state as? Load.Ready)?.value.orEmpty()
    if (own.isEmpty()) return
    val usual = stringResource(R.string.usual_account)
    PickField(stringResource(R.string.bank_account), listOf(Choice("", usual, usual)) + own.map { Choice(it.id, it.name, it.name) }, chosen.orEmpty()) { onPick(it.ifEmpty { null }) }
}

@Composable
fun ReferenceField(value: String, onChange: (String) -> Unit) = Field(
    value, onChange, stringResource(R.string.reference_optional),
    caps = KeyboardCapitalization.None, help = stringResource(R.string.reference_help),
)

/** The id is made once, so pressing Save again after a problem cannot pay twice. */
suspend fun AppState.input(pay: MutableState<Pay>): PaymentInput {
    if (pay.value.id.isEmpty()) {
        val id = read { newId() }
        pay.value = pay.value.copy(id = id)
    }
    val p = pay.value
    return PaymentInput(p.id, p.method.code, number(p.amount, 2, "amount"), if (p.method == Method.Cash) "" else p.reference,
        p.account.takeIf { p.method in listOf(Method.Upi, Method.Bank, Method.Card) }, p.chequeDate.takeIf { p.method == Method.Cheque })
}

/** Several methods for one bill: an amount beside each one that was used. */
@Composable
fun SplitPayment(total: Long, old: List<PaymentInput>, onClose: () -> Unit, onDone: (List<PaymentInput>) -> Unit) {
    var amounts by rememberSaveable { mutableStateOf(Method.entries.map { m -> old.find { it.method == m.code }?.let { plain(it.amountPaise, 2) } ?: "" }) }
    var reference by rememberSaveable { mutableStateOf(old.firstNotNullOfOrNull { it.reference.ifEmpty { null } } ?: "") }
    val typed = amounts.sumOf { runCatching { number(it, 2, "amount") }.getOrDefault(0) }
    Ask(stringResource(R.string.split_payment), stringResource(R.string.done), onClose, amounts, onYes = {
        val rows = Method.entries.mapIndexed { i, m ->
            PaymentInput("", m.code, number(amounts[i], 2, "amount"), if (m == Method.Cash) "" else reference)
        }
        onDone(rows.filter { it.amountPaise > 0 })
    }) {
        Text(stringResource(R.string.still_to_pay, rupees((total - typed).coerceAtLeast(0))))
        Column {
            Method.entries.forEachIndexed { i, m ->
                MoneyField(amounts[i], { v -> amounts = amounts.toMutableList().also { it[i] = v } }, stringResource(m.label))
            }
        }
        ReferenceField(reference) { reference = it }
    }
}
