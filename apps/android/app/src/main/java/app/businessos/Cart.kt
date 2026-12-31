package app.businessos

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.businessos.ui.price
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import uniffi.bos_core.BillInput
import uniffi.bos_core.BillLineInput
import uniffi.bos_core.Discount
import uniffi.bos_core.DocType
import uniffi.bos_core.Party
import uniffi.bos_core.PaymentInput
import uniffi.bos_core.Product

data class CartLine(
    val product: Product,
    val qty: Long,
    val free: Long = 0,
    val price: Long = product.sellingPriceE4,
    val includesTax: Boolean = product.priceIncludesTax,
    val discount: Discount = Discount.None,
    /** Line of the quotation, order or challan that this line comes from. */
    val source: String? = null,
    val unit: String = product.unit,
    /** Empty: the core takes the batch that expires first. */
    val batch: String? = null,
    val serials: List<String> = emptyList(),
    /** Typed by the user, so a price list does not change it any more. */
    val own: Boolean = false,
    /** The price list that gave the price. */
    val list: String = "",
)

/** Why something unusual was sold all the same. It is kept with the bill. */
data class Reasons(val oversell: String? = null, val expired: String? = null, val limit: String? = null)

private fun empty(type: DocType) = BillInput(
    id = "", docType = type, partyId = null, lines = emptyList(), charges = emptyList(), discount = Discount.None,
    notes = "", terms = null, dueDate = null, placeOfSupply = null, zeroRatedWithTax = false, sourceId = null,
    oversellReason = null, payments = emptyList(), useCreditPaise = 0,
)

/**
 * The document being typed. It is always kept in the database as a draft, so a closed app does
 * not lose it, and holding a bill only means starting another one.
 */
class Cart(private val app: AppState) {
    val lines = mutableStateListOf<CartLine>()
    var party by mutableStateOf<Party?>(null)
        private set

    /** Everything except the lines and the customer. */
    var head by mutableStateOf(empty(DocType.TAX_INVOICE))
        private set
    private val saving = Mutex()

    suspend fun add(p: Product, unit: String = p.unit, qty: Long = 1000) {
        val i = lines.indexOfFirst { it.product.id == p.id && it.unit == unit }
        if (i < 0) lines.add(offered(CartLine(p, qty, unit = unit))) else lines[i] = offered(lines[i].copy(qty = lines[i].qty + qty))
        save()
    }

    /** Puts what a scanned code means into the bill. False when nobody has this code. */
    suspend fun scan(code: String): Boolean {
        val found = app.read { scan(code) } ?: return false
        add(found.product, found.unit, found.qtyE3 ?: 1000)
        return true
    }

    /** Price and free goods of the core for this customer and quantity. */
    private suspend fun offered(line: CartLine): CartLine {
        if (line.own) return line
        val o = app.read { offer(line.product.id, line.unit, line.qty, party?.id) }
        return line.copy(price = o.unitPriceE4, free = o.freeQtyE3, list = o.priceList)
    }

    suspend fun change(index: Int, line: CartLine?) {
        if (index !in lines.indices) return
        if (line == null || line.qty <= 0) lines.removeAt(index) else lines[index] = offered(line)
        save()
    }

    suspend fun choose(p: Party?) {
        party = p
        for (i in lines.indices) lines[i] = offered(lines[i])
        save()
    }

    suspend fun change(edit: (BillInput) -> BillInput) {
        head = edit(head)
        save()
    }

    /** Throws the document away. */
    suspend fun clear() {
        lines.clear()
        party = null
        save()
        head = empty(DocType.TAX_INVOICE)
    }

    /** Starts a new document. The one in work stays in the list of held bills. */
    suspend fun start(type: DocType) = show(empty(type))

    suspend fun resume(draft: String) = show(app.read { draft(draft) })

    /** Shows a copy or the next document made by the core. */
    suspend fun show(bill: BillInput) {
        val rows = bill.lines.mapNotNull { l ->
            val product = runCatching { app.read { product(l.productId) } }.getOrNull() ?: return@mapNotNull null
            val unit = l.unit.ifEmpty { product.unit }
            val offer = runCatching { app.read { offer(product.id, unit, l.qtyE3, bill.partyId) } }.getOrNull()
            CartLine(
                product, l.qtyE3, l.freeQtyE3, l.unitPriceE4, l.priceIncludesTax, l.discount, l.sourceItemId, unit, l.batchId, l.serials,
                own = l.sourceItemId != null || offer?.unitPriceE4 != l.unitPriceE4 || offer.freeQtyE3 != l.freeQtyE3,
                list = offer?.priceList.orEmpty(),
            )
        }
        val who = bill.partyId?.let { id -> runCatching { app.read { party(id) } }.getOrNull() }
        lines.clear()
        lines.addAll(rows)
        party = who
        head = bill.copy(lines = emptyList())
        save()
    }

    /** Saves the document and empties the cart, in one step that leaving the screen cannot split. */
    suspend fun sell(payments: List<PaymentInput>, credit: Long, reasons: Reasons): String = app.finish {
        save()
        val bill = toBill().copy(
            payments = payments, useCreditPaise = credit,
            oversellReason = reasons.oversell, expiredReason = reasons.expired, limitReason = reasons.limit,
        )
        app.write { finalizeBill(bill) }
        lines.clear()
        party = null
        head = empty(DocType.TAX_INVOICE)
        app.read { setSetting("cart", "") }
        bill.id
    }

    fun toBill() = head.copy(
        partyId = party?.id,
        lines = lines.map {
            BillLineInput(it.product.id, it.qty, it.free, it.price, it.includesTax, it.discount, it.source, it.unit, it.batch, it.serials)
        },
    )

    /** The id stays the same until the bill is saved, so two taps make one bill. */
    private suspend fun save() = saving.withLock {
        if (head.id.isEmpty() && lines.isNotEmpty()) {
            val id = app.read { newId() }
            head = head.copy(id = id)
        }
        val bill = toBill()
        if (bill.id.isEmpty()) return@withLock
        app.read {
            if (bill.lines.isEmpty()) deleteDraft(bill.id) else saveDraft(bill)
            setSetting("cart", if (bill.lines.isEmpty()) "" else bill.id)
        }
    }

    suspend fun restore() {
        lines.clear()
        party = null
        head = empty(DocType.TAX_INVOICE)
        val id = app.read { setting("cart") }.orEmpty()
        // The app may have been closed just after the bill was saved: then the draft is gone.
        if (id.isNotEmpty()) runCatching { resume(id) }
    }
}
