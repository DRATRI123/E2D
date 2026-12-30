package app.businessos

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import org.json.JSONArray
import org.json.JSONObject
import uniffi.bos_core.Bill
import uniffi.bos_core.BillLine
import uniffi.bos_core.Discount
import uniffi.bos_core.Party
import uniffi.bos_core.Payment
import uniffi.bos_core.Product

data class CartLine(
    val product: Product,
    val qty: Long,
    val free: Long = 0,
    val price: Long = product.sellingPriceE4,
    val includesTax: Boolean = product.priceIncludesTax,
    val discount: Discount = Discount.None,
)

/** The bill being typed. It is kept in the database, so a closed app does not lose it. */
class Cart(private val app: AppState) {
    val lines = mutableStateListOf<CartLine>()
    var party by mutableStateOf<Party?>(null)
        private set
    var discount by mutableStateOf<Discount>(Discount.None)
        private set
    private var id = ""

    suspend fun add(p: Product) {
        val i = lines.indexOfFirst { it.product.id == p.id }
        if (i < 0) lines.add(CartLine(p, 1000)) else lines[i] = lines[i].copy(qty = lines[i].qty + 1000)
        save()
    }

    suspend fun change(index: Int, line: CartLine?) {
        if (line == null || line.qty <= 0) lines.removeAt(index) else lines[index] = line
        save()
    }

    suspend fun choose(p: Party?) {
        party = p
        save()
    }

    suspend fun giveDiscount(d: Discount) {
        discount = d
        save()
    }

    suspend fun clear() {
        lines.clear()
        party = null
        discount = Discount.None
        id = ""
        save()
    }

    /** Saves the bill and empties the cart, in one step that leaving the screen cannot split. */
    suspend fun sell(payment: Payment?, oversell: String?): String = app.finish {
        val bill = toBill(payment, oversell)
        app.write { finalizeBill(bill) }
        clear()
        bill.id
    }

    /** The id stays the same until the bill is saved, so two taps make one bill. */
    private suspend fun toBill(payment: Payment?, oversell: String?): Bill {
        if (id.isEmpty()) {
            id = app.read { newId() }
            save()
        }
        return preview().copy(id = id, payment = payment, oversellReason = oversell)
    }

    fun preview() = Bill(
        id = "",
        partyId = party?.id,
        lines = lines.map { BillLine(it.product.id, it.qty, it.free, it.price, it.includesTax, it.discount) },
        discount = discount,
        notes = "",
        oversellReason = null,
        payment = null,
    )

    private suspend fun save() {
        val rows = JSONArray()
        for (l in lines) rows.put(
            JSONObject().put("product", l.product.id).put("qty", l.qty).put("free", l.free)
                .put("price", l.price).put("tax", l.includesTax).put("discount", write(l.discount)),
        )
        val json = JSONObject().put("id", id).put("party", party?.id ?: "")
            .put("discount", write(discount)).put("lines", rows)
        app.read { setSetting("cart", json.toString()) }
    }

    suspend fun restore() {
        val text = app.read { setting("cart") } ?: return
        val json = JSONObject(text)
        id = json.getString("id")
        // The app may have been closed just after the bill was saved.
        if (id.isNotEmpty() && runCatching { app.read { bill(id) } }.isSuccess) return clear()
        discount = parse(json.getString("discount"))
        party = json.getString("party").takeIf { it.isNotEmpty() }
            ?.let { p -> runCatching { app.read { party(p) } }.getOrNull() }
        val rows = json.getJSONArray("lines")
        for (i in 0 until rows.length()) {
            val r = rows.getJSONObject(i)
            val product = runCatching { app.read { product(r.getString("product")) } }.getOrNull() ?: continue
            lines.add(
                CartLine(
                    product, r.getLong("qty"), r.getLong("free"), r.getLong("price"),
                    r.getBoolean("tax"), parse(r.getString("discount")),
                ),
            )
        }
    }

    private fun write(d: Discount) = when (d) {
        is Discount.None -> ""
        is Discount.Amount -> "a${d.paise}"
        is Discount.Percent -> "p${d.bp}"
    }

    private fun parse(s: String): Discount = when (s.firstOrNull()) {
        'a' -> Discount.Amount(s.drop(1).toLong())
        'p' -> Discount.Percent(s.drop(1).toLong())
        else -> Discount.None
    }
}
