package app.businessos.ui

import android.content.ActivityNotFoundException
import android.content.Context
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import app.businessos.AppState
import app.businessos.R
import java.io.IOException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import uniffi.bos_core.CoreException

val LocalApp = staticCompositionLocalOf<AppState> { error("no app state") }

sealed interface Load<out T> {
    data object Waiting : Load<Nothing>
    data class Failed(val error: Throwable) : Load<Nothing>
    data class Ready<T>(val value: T) : Load<T>
}

/** Loads again when a key or any saved data changes, and keeps the old value on screen meanwhile. */
@Composable
fun <T> rememberLoad(vararg keys: Any?, block: suspend AppState.() -> T): State<Load<T>> {
    val app = LocalApp.current
    val state = remember(*keys) { mutableStateOf<Load<T>>(Load.Waiting) }
    LaunchedEffect(*keys, app.version) {
        state.value = attempt { app.block() }.fold({ Load.Ready(it) }, { Load.Failed(it) })
    }
    return state
}

private suspend fun <T> attempt(block: suspend () -> T): Result<T> = try {
    Result.success(block())
} catch (e: CancellationException) {
    throw e
} catch (e: Exception) {
    Result.failure(e)
}

/** One button press: shows that work is going on, refuses a second press, keeps the error. */
class Action(private val scope: CoroutineScope) {
    var busy by mutableStateOf(false)
        private set
    var error by mutableStateOf<Throwable?>(null)

    fun run(block: suspend () -> Unit) {
        if (busy) return
        busy = true
        error = null
        scope.launch {
            try {
                error = attempt(block).exceptionOrNull()
            } finally {
                busy = false
            }
        }
    }
}

@Composable
fun rememberAction(): Action {
    val scope = rememberCoroutineScope()
    return remember { Action(scope) }
}

const val PAGE = 50

/** A long list that loads the next page when the user nears its end. */
class Paged<T>(private val load: suspend (T?) -> List<T>) {
    val items = mutableStateListOf<T>()
    var ready by mutableStateOf(false)
        private set
    var error by mutableStateOf<Throwable?>(null)
        private set
    private var end = false
    private var loading = false

    suspend fun next() {
        if (end || loading) return
        loading = true
        try {
            attempt { load(items.lastOrNull()) }
                .onSuccess {
                    items.addAll(it)
                    end = it.size < PAGE
                    error = null
                }
                .onFailure { error = it }
            ready = true
        } finally {
            loading = false
        }
    }
}

@Composable
fun <T> rememberPaged(vararg keys: Any?, load: suspend AppState.(T?) -> List<T>): Paged<T> {
    val app = LocalApp.current
    var shown by remember { mutableStateOf(Paged<T> { emptyList() }) }
    LaunchedEffect(*keys, app.version) {
        // The new list replaces the old one only when its first page is there: no flicker.
        val next = Paged<T> { app.load(it) }
        next.next()
        shown = next
    }
    return shown
}

/** Turns an error code of the core into a sentence that says what to do. */
fun errorText(context: Context, e: Throwable): String {
    if (e is java.io.IOException) return context.getString(R.string.err_file, e.message.orEmpty())
    if (e is ActivityNotFoundException) return context.getString(R.string.err_no_picker)
    if (e is SecurityException) return context.getString(R.string.err_no_access)
    if (e is CoreException.NotAllowed) return context.getString(R.string.why_not_allowed)
    if (e !is CoreException.Failed) return context.getString(R.string.err_other, e.message ?: e.javaClass.simpleName)
    @StringRes val id = when (e.code) {
        "cannot_open" -> R.string.err_cannot_open
        "newer_data" -> R.string.err_newer_data
        "required" -> return context.getString(R.string.err_required, fieldName(context, e.detail))
        "invalid" -> return context.getString(R.string.err_invalid, fieldName(context, e.detail))
        "phone_exists" -> R.string.err_phone_exists
        "barcode_exists" -> R.string.err_barcode_exists
        "above_mrp" -> R.string.err_above_mrp
        "no_tax_rate" -> R.string.err_no_tax_rate
        "not_enough_stock" -> R.string.err_not_enough_stock
        "date_before_last_bill" -> R.string.err_date_before_last_bill
        "payment_too_large" -> R.string.err_payment_too_large
        "bill_cancelled" -> R.string.err_bill_cancelled
        "refund_needed" -> R.string.err_refund_needed
        "has_follower" -> R.string.err_has_follower
        "not_open" -> R.string.err_not_open
        "more_than_left" -> R.string.err_more_than_left
        "payment_cancelled" -> R.string.err_payment_cancelled
        "payment_refunded" -> R.string.err_payment_refunded
        "opening_used" -> R.string.err_opening_used
        "card_number" -> R.string.err_card_number
        "other_branch" -> R.string.err_other_branch
        "picture_too_large" -> R.string.err_picture_too_large
        "composition_zero_rated" -> R.string.err_composition_zero_rated
        "gstin_exists" -> R.string.err_gstin_exists
        "already_exists" -> R.string.err_already_exists
        "busy" -> R.string.err_busy
        "weak_password" -> R.string.err_weak_password
        "no_backup_password" -> R.string.err_no_backup_password
        "wrong_backup_password" -> R.string.err_wrong_backup_password
        "backup_damaged" -> R.string.err_backup_damaged
        "export_failed" -> R.string.err_export_failed
        "file_too_large" -> R.string.err_file_too_large
        "file_unreadable" -> R.string.err_file_unreadable
        "file_empty" -> R.string.err_file_empty
        "backup_not_saved" -> R.string.err_backup_not_saved
        "no_bill_yet" -> R.string.err_no_bill_yet
        "bill_empty" -> R.string.err_bill_empty
        "bad_quantity" -> R.string.err_bad_quantity
        "bad_price" -> R.string.err_bad_price
        "discount_too_large" -> R.string.err_discount_too_large
        "amount_too_large" -> R.string.err_amount_too_large
        "gstin_format" -> R.string.err_gstin_format
        "gstin_state" -> R.string.err_gstin_state
        "gstin_checksum" -> R.string.err_gstin_checksum
        "seller_state_missing" -> R.string.err_seller_state_missing
        "composition_inter_state" -> R.string.err_composition_inter_state
        "wrong_pin" -> if (e.detail == "0") R.string.err_wrong_pin else R.string.err_wrong_pin_wait
        "bad_pin" -> R.string.err_bad_pin
        "storage_full_or_blocked" -> R.string.err_storage
        "pdf_failed" -> R.string.err_pdf
        "expired" -> R.string.err_expired
        "batch_blocked" -> R.string.err_batch_blocked
        "batch_differs" -> R.string.err_batch_differs
        "serials_needed" -> R.string.err_serials_needed
        "bill_entered" -> R.string.err_bill_entered
        "period_locked" -> R.string.err_period_locked
        "total_differs" -> R.string.err_total_differs
        "transfer_serials" -> R.string.err_transfer_serials
        "costing_locked" -> R.string.err_costing_locked
        "coupon_not_valid" -> R.string.err_coupon_not_valid
        "over_limit" -> R.string.err_over_limit
        "not_balanced" -> R.string.err_not_balanced
        "protected_account" -> R.string.err_protected_account
        "account_in_use" -> R.string.err_account_in_use
        "shift_open" -> R.string.err_shift_open
        "year_not_ready" -> R.string.err_year_not_ready
        "on_statement" -> R.string.err_on_statement
        "prescription_needed" -> R.string.err_prescription_needed
        "state_missing" -> R.string.err_state_missing
        "gstin_missing" -> R.string.err_gstin_missing
        "hsn_missing" -> R.string.err_hsn_missing
        "hsn_short" -> R.string.err_hsn_short
        "einvoice_not_needed" -> R.string.err_einvoice_not_needed
        "name_short" -> R.string.err_name_short
        "address_missing" -> R.string.err_address_missing
        "city_missing" -> R.string.err_city_missing
        "pin_missing" -> R.string.err_pin_missing
        "number_not_allowed" -> R.string.err_number_not_allowed
        "too_many_lines" -> R.string.err_too_many_lines
        "eway_not_possible" -> R.string.err_eway_not_possible
        "purpose_missing" -> R.string.err_purpose_missing
        "distance_wrong" -> R.string.err_distance_wrong
        "transport_missing" -> R.string.err_transport_missing
        "vehicle_missing" -> R.string.err_vehicle_missing
        "transport_paper_missing" -> R.string.err_transport_paper_missing
        "not_found" -> R.string.err_not_found
        "not_allowed" -> R.string.why_not_allowed
        "other_device" -> R.string.err_other_device
        "still_loading" -> R.string.err_still_loading
        "not_sent" -> R.string.err_not_sent
        "already_set_up" -> R.string.err_already_set_up
        "offline", "server_down" -> R.string.err_offline
        "other_server" -> R.string.err_other_server
        "bad_address" -> R.string.err_bad_address
        "not_linked" -> R.string.err_not_linked
        "not_signed_in" -> R.string.err_not_signed_in
        "removed" -> R.string.phone_removed_text
        "wrong_password" -> R.string.err_wrong_login
        "too_many_tries" -> R.string.err_too_many_tries
        "bad_code" -> R.string.err_bad_code
        "login_taken" -> R.string.err_login_taken
        "not_ready" -> R.string.err_not_ready
        "newer_app" -> R.string.err_newer_app
        "bad_change", "internal" -> R.string.err_server_fault
        else -> return context.getString(R.string.err_other, "${e.code} ${e.detail}")
    }
    return context.getString(id, e.detail)
}

private fun fieldName(context: Context, field: String): String = when (field) {
    "business_name" -> R.string.business_name
    "name" -> R.string.name
    "state" -> R.string.state
    "reason" -> R.string.reason
    "phone" -> R.string.phone
    "price" -> R.string.price
    "mrp" -> R.string.mrp
    "hsn" -> R.string.hsn
    "quantity" -> R.string.quantity
    "amount" -> R.string.amount
    "registration" -> R.string.gst_registration
    "upi_id" -> R.string.upi_id
    "due_days" -> R.string.due_days
    "period" -> R.string.period
    "due_date" -> R.string.due_date
    "customer_type" -> R.string.gst_treatment
    "charge_name" -> R.string.charge_name
    "expense_head" -> R.string.expense_head
    "gstin" -> R.string.gstin
    "tax" -> R.string.gst_rate
    "lut" -> R.string.lut
    "picture" -> R.string.picture
    "customer", "party" -> R.string.customer
    "payment_method" -> R.string.paid_by
    "date" -> R.string.date
    "batch_no" -> R.string.batch_no
    "expiry" -> R.string.expiry
    "supplier" -> R.string.supplier
    "bill_number" -> R.string.bill_number
    "reverse_charge" -> R.string.reverse_charge
    "reverse_charge_return" -> R.string.reverse_charge_return
    "pan" -> R.string.pan
    "credit_limit" -> R.string.credit_limit
    "unit" -> R.string.unit
    "parts" -> R.string.parts
    "tracking" -> R.string.tracking
    "source" -> R.string.source
    "coupon" -> R.string.coupon
    "account" -> R.string.account
    "account_kind" -> R.string.account_kind
    "last4" -> R.string.last4
    "bank_columns" -> R.string.bank_columns
    "bank_account" -> R.string.bank_account
    "voucher" -> R.string.voucher
    "bank_line" -> R.string.bank_line
    "entry" -> R.string.entry
    "shift" -> R.string.shift
    "record" -> R.string.record
    "pin" -> R.string.pin
    "irn" -> R.string.irn
    "eway_number" -> R.string.eway_number
    "ack_number" -> R.string.ack_number
    "distance" -> R.string.distance
    "vehicle" -> R.string.vehicle
    "form" -> R.string.form
    "schedule" -> R.string.schedule
    "ayurveda_kind" -> R.string.ayurveda_kind
    "shelf_life" -> R.string.shelf_life
    "batch_tracking" -> R.string.batch_tracking
    "scale" -> R.string.scale
    "attachments" -> R.string.attachments
    "item" -> R.string.item
    "barcode" -> R.string.barcode
    "discount" -> R.string.discount
    "notes" -> R.string.notes
    "cheque" -> R.string.cheque
    "patient" -> R.string.patient
    "prescriber" -> R.string.prescriber
    "prescriber_address" -> R.string.prescriber_address
    "prescribed_on" -> R.string.prescribed_on
    "login" -> R.string.login_name
    "password" -> R.string.password
    "role" -> R.string.role
    "title" -> R.string.what_to_do
    "person", "user" -> R.string.person
    "branch" -> R.string.branch
    else -> null
}?.let(context::getString) ?: field
