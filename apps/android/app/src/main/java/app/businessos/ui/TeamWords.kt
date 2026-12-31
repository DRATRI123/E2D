package app.businessos.ui

import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import app.businessos.R
import app.businessos.device.device
import uniffi.bos_core.formatQuantity

/** Names for the codes of the core: roles, rights, reasons, questions and what people did. */
@Composable
private fun named(code: String, @StringRes id: Int?): String = if (id == null) code else stringResource(id)

@Composable
fun roleName(code: String): String = named(code, when (code) {
    "owner" -> R.string.role_owner
    "administrator" -> R.string.role_administrator
    "manager" -> R.string.role_manager
    "accountant" -> R.string.role_accountant
    "salesperson" -> R.string.role_salesperson
    "warehouse_manager" -> R.string.role_warehouse
    "cashier" -> R.string.role_cashier
    "marketing_manager" -> R.string.role_marketing
    "pharmacist" -> R.string.role_pharmacist
    "delivery" -> R.string.role_delivery
    "view_only" -> R.string.role_view
    else -> null
})

@Composable
fun rightName(code: String): String = named(code, when (code) {
    "sell" -> R.string.right_sell
    "sell_return" -> R.string.right_sell_return
    "sell_cancel" -> R.string.right_sell_cancel
    "change_price" -> R.string.right_change_price
    "sell_below_stock" -> R.string.right_sell_below_stock
    "over_credit" -> R.string.right_over_credit
    "receive_money" -> R.string.right_receive_money
    "pay_back" -> R.string.right_pay_back
    "cancel_payment" -> R.string.right_cancel_payment
    "cash_shift" -> R.string.right_cash_shift
    "edit_parties" -> R.string.right_edit_parties
    "edit_credit" -> R.string.right_edit_credit
    "edit_products" -> R.string.right_edit_products
    "edit_prices" -> R.string.right_edit_prices
    "buy" -> R.string.right_buy
    "pay_supplier" -> R.string.right_pay_supplier
    "adjust_stock" -> R.string.right_adjust_stock
    "move_stock" -> R.string.right_move_stock
    "count_stock" -> R.string.right_count_stock
    "expenses" -> R.string.right_expenses
    "bank" -> R.string.right_bank
    "books" -> R.string.right_books
    "lock_books" -> R.string.right_lock_books
    "see_cost" -> R.string.right_see_cost
    "see_books" -> R.string.right_see_books
    "see_reports" -> R.string.right_see_reports
    "gst" -> R.string.gst_returns
    "see_prescriptions" -> R.string.right_see_prescriptions
    "see_activity" -> R.string.right_see_activity
    "export" -> R.string.right_export
    "approve" -> R.string.right_approve
    "settings" -> R.string.right_settings
    "staff" -> R.string.right_staff
    "tasks" -> R.string.right_tasks
    else -> null
})

/** Why the server did not accept a change. */
@Composable
fun refusalText(code: String): String = stringResource(when (code) {
    "already_done" -> R.string.why_already_done
    "changed_meanwhile" -> R.string.why_changed_meanwhile
    "cancelled" -> R.string.why_cancelled
    "not_allowed" -> R.string.why_not_allowed
    "period_locked" -> R.string.why_period_locked
    "missing" -> R.string.why_missing
    "depends_on" -> R.string.why_depends_on
    "removed" -> R.string.why_removed
    "held" -> R.string.why_held
    "owner_refused" -> R.string.why_owner_refused
    "last_owner" -> R.string.why_last_owner
    else -> R.string.why_other
}, code)

/** Name of a question and what the person can do about it. */
@Composable
fun questionText(kind: String): Pair<String, String> {
    val (name, help) = when (kind) {
        "two_values" -> R.string.ask_two_values to R.string.ask_two_values_help
        "server_kept" -> R.string.ask_server_kept to R.string.ask_two_values_help
        "removed" -> R.string.ask_removed to R.string.ask_removed_help
        "stock_below_zero" -> R.string.ask_below_zero to R.string.ask_below_zero_help
        "paid_twice" -> R.string.ask_paid_twice to R.string.ask_paid_twice_help
        "used_twice" -> R.string.ask_used_twice to R.string.ask_used_twice_help
        "returned_more" -> R.string.ask_returned_more to R.string.ask_returned_more_help
        "converted_more" -> R.string.ask_converted_more to R.string.ask_converted_more_help
        "serial_twice" -> R.string.ask_serial_twice to R.string.ask_serial_twice_help
        "same_phone" -> R.string.ask_same_phone to R.string.ask_same_phone_help
        "same_barcode" -> R.string.ask_same_barcode to R.string.ask_same_code_help
        "same_sku" -> R.string.ask_same_sku to R.string.ask_same_code_help
        "source_cancelled" -> R.string.ask_source_cancelled to R.string.ask_source_cancelled_help
        "low_price" -> R.string.ask_low_price to R.string.ask_low_price_help
        else -> R.string.ask_other to R.string.ask_other_help
    }
    return stringResource(name) to stringResource(help)
}

/** The field of a record that two people changed, or null when its name would help nobody. */
@Composable
fun fieldName(field: String): String? {
    @StringRes val name = when (field) {
        "name" -> R.string.name
        "name_alt" -> R.string.second_name
        "phone" -> R.string.phone
        "address" -> R.string.address
        "city" -> R.string.city
        "pin" -> R.string.pin
        "state_code" -> R.string.state
        "gstin" -> R.string.gstin
        "pan" -> R.string.pan
        "licence_no" -> R.string.party_licence
        "credit_days" -> R.string.due_days
        "credit_limit_paise" -> R.string.credit_limit
        "price_list_id" -> R.string.price_list
        "barcode" -> R.string.barcode
        "hsn" -> R.string.hsn
        "unit" -> R.string.unit
        "tax_category_code" -> R.string.tax_table
        "selling_price_e4" -> R.string.selling_price
        "price_e4" -> R.string.price
        "purchase_price_e4" -> R.string.purchase_price
        "mrp_paise" -> R.string.mrp
        "price_includes_tax" -> R.string.price_includes_gst
        "low_stock_e3" -> R.string.low_stock_at
        "sku" -> R.string.own_code
        "category" -> R.string.category
        "brand" -> R.string.brand
        "manufacturer" -> R.string.maker
        "description", "details" -> R.string.details
        "percent_off_bp", "percent_bp" -> R.string.in_percent
        "amount_paise" -> R.string.amount
        "valid_from" -> R.string.from
        "valid_to" -> R.string.valid_until
        "title" -> R.string.what_to_do
        "for_user" -> R.string.for_whom
        "due_on" -> R.string.due_date
        "code" -> R.string.coupon_code
        "role", "custom_role_id" -> R.string.role
        "branch_id" -> R.string.branch
        "scope" -> R.string.may_see
        "expires_on" -> R.string.expiry
        "batch_no" -> R.string.batch_no
        "limits_json" -> R.string.limits
        "rights_json" -> R.string.rights
        else -> return null
    }
    return stringResource(name)
}

/** A value of the database as people write it. */
@Composable
fun fieldValue(field: String, value: String): String {
    val n = value.toLongOrNull()
    return when {
        value.isEmpty() || value == "null" -> stringResource(R.string.empty_value)
        n != null && field.endsWith("_paise") -> rupees(n)
        n != null && field.endsWith("_e4") -> price(n)
        n != null && field.endsWith("_e3") -> formatQuantity(n)
        n != null && field.endsWith("_bp") -> percent(n)
        field == "price_includes_tax" -> stringResource(if (n == 1L) R.string.yes else R.string.no)
        field == "role" -> roleName(value)
        field == "scope" -> stringResource(if (value == "all") R.string.scope_all else if (value == "branch") R.string.scope_branch else R.string.scope_own)
        field == "valid_from" || field == "valid_to" || field == "due_on" || field == "expires_on" -> day(value)
        else -> value
    }
}

/** "party.updated" in words: the kind of record and what happened to it. */
@Composable
fun eventName(event: String): String {
    val (what, did) = event.split(".", limit = 2).let { it[0] to it.getOrElse(1) { "" } }
    @StringRes val record = when (what) {
        "account" -> R.string.account
        "approval" -> R.string.approvals
        "attachment" -> R.string.picture
        "attendance" -> R.string.attendance
        "bank_line", "bank_statement" -> R.string.bank_line
        "batch" -> R.string.batch_no
        "branch" -> R.string.branch
        "business" -> R.string.company_details
        "cheque" -> R.string.cheque
        "coupon" -> R.string.coupon
        "device" -> R.string.device
        "document" -> R.string.bill
        "expense" -> R.string.expense
        "government_number", "return" -> R.string.gst_returns
        "medicine", "prescription" -> R.string.medicines
        "party" -> R.string.party
        "payment" -> R.string.payment
        "period", "year" -> R.string.right_lock_books
        "price_list", "scheme" -> R.string.prices_and_offers
        "product" -> R.string.item
        "question" -> R.string.questions
        "role" -> R.string.role
        "shift" -> R.string.shift
        "stock", "stock_level", "warehouse" -> R.string.stock
        "stock_count" -> R.string.right_count_stock
        "target" -> R.string.targets
        "task" -> R.string.tasks
        "transfer" -> R.string.right_move_stock
        "user" -> R.string.person
        "voucher" -> R.string.voucher
        else -> R.string.settings
    }
    @StringRes val change = when (did) {
        "created", "added", "asked", "imported", "opened", "started" -> R.string.did_made
        "finalized", "done", "finished", "filed", "file_made", "closed", "cleared", "matched", "marked" -> R.string.did_done
        "cancelled", "taken_back", "refunded", "released", "reopened" -> R.string.did_undone
        "archived", "removed", "hidden", "left" -> R.string.did_removed
        "paid", "received", "used" -> R.string.did_paid
        "answered" -> R.string.did_answered
        "sent" -> R.string.did_sent
        else -> R.string.did_changed
    }
    return stringResource(record) + " · " + stringResource(change)
}

/** What a person needs somebody else's yes for. */
@Composable
fun needText(right: String, what: String, amount: Long): String = when {
    what == "discount" -> stringResource(R.string.need_discount, percent(amount))
    amount > 0 -> rightName(right) + ": " + rupees(amount)
    else -> rightName(right)
}

fun percent(bp: Long): String = java.math.BigDecimal.valueOf(bp, 2).stripTrailingZeros().toPlainString() + " %"
