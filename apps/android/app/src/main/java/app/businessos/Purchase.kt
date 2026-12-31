package app.businessos

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.businessos.ui.price
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import uniffi.bos_core.BatchInput
import uniffi.bos_core.Discount
import uniffi.bos_core.DocType
import uniffi.bos_core.Party
import uniffi.bos_core.PaymentInput
import uniffi.bos_core.Product
import uniffi.bos_core.PurchaseInput
import uniffi.bos_core.PurchaseLine

/** One product on a purchase. */
data class BuyLine(val product: Product, val line: PurchaseLine)

fun emptyPurchase(type: DocType) = PurchaseInput(
    id = "", docType = type, partyId = "", lines = emptyList(), charges = emptyList(), discount = Discount.None, notes = "", terms = "",
    refNumber = "", refDate = null, date = null, dueDate = null, reverseCharge = false, withoutTax = false, claimCredit = true,
    supplierTotal = null, sourceId = null, payments = emptyList(), useCreditPaise = 0,
)

fun buyLine(p: Product, unit: String = p.unit, qty: Long = 1000, price: Long = p.purchasePriceE4) =
    PurchaseLine(p.id, qty, 0, unit, price, false, Discount.None, null, BatchInput(), emptyList(), 0, 0)

/** The purchase being typed. It is kept in the database, so a closed app does not lose it. */
class PurchaseDesk(private val app: AppState) {
    val lines = mutableStateListOf<BuyLine>()
    var supplier by mutableStateOf<Party?>(null)
        private set

    /** Everything except the lines and the supplier. */
    var head by mutableStateOf(emptyPurchase(DocType.PURCHASE_INVOICE))
        private set
    private val saving = Mutex()

    fun toInput() = head.copy(partyId = supplier?.id.orEmpty(), lines = lines.map { it.line })

    suspend fun start(type: DocType) = show(emptyPurchase(type))

    suspend fun show(p: PurchaseInput) {
        val rows = p.lines.mapNotNull { l ->
            runCatching { app.read { product(l.productId) } }.getOrNull()?.let { BuyLine(it, l) }
        }
        supplier = if (p.partyId.isEmpty()) null else runCatching { app.read { party(p.partyId) } }.getOrNull()
        lines.clear()
        lines.addAll(rows)
        head = p.copy(lines = emptyList())
        keep()
    }

    suspend fun choose(p: Party) {
        supplier = p
        keep()
    }

    suspend fun change(edit: (PurchaseInput) -> PurchaseInput) {
        head = edit(head)
        keep()
    }

    /** Null removes the line. A line after the last one is added. */
    suspend fun put(index: Int, line: BuyLine?) {
        when {
            line == null -> if (index in lines.indices) lines.removeAt(index)
            index in lines.indices -> lines[index] = line
            else -> lines.add(line)
        }
        keep()
    }

    suspend fun save(payments: List<PaymentInput>, credit: Long): String = app.finish {
        keep()
        val p = toInput().copy(payments = payments, useCreditPaise = credit)
        app.write {
            savePurchase(p)
            keepPurchase(null)
        }
        lines.clear()
        supplier = null
        head = emptyPurchase(DocType.PURCHASE_INVOICE)
        p.id
    }

    suspend fun restore() {
        lines.clear()
        supplier = null
        head = emptyPurchase(DocType.PURCHASE_INVOICE)
        runCatching { app.read { keptPurchase() } }.getOrNull()?.let { show(it) }
    }

    /** The id stays the same until it is saved, so two taps make one purchase. */
    private suspend fun keep() = saving.withLock {
        if (head.id.isEmpty() && lines.isNotEmpty()) {
            val id = app.read { newId() }
            head = head.copy(id = id)
        }
        val p = toInput().takeIf { it.lines.isNotEmpty() }
        app.read { keepPurchase(p) }
    }
}
