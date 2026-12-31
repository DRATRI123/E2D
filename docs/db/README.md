# Database design

- `migrations/sqlite/`: the real tables. `0001_core.sql` is R1, `0002_daily_billing.sql` adds R2, `0003_purchases_books.sql` adds R3. A new step runs in one transaction after an automatic copy of the file. `0001` to `0003` are on phones since version 0.3.0 and must never change; the next change is `0004`.
- `docs/db/design_r4.sql`: the planned tables for R4. A test (`crates/storage_sqlite/tests/design.rs`) adds them to a database that already has a bill, so the plan is known to fit.
- PostgreSQL gets the same tables in R4, with `org_id` on every table and row-level security.

## Rules used everywhere

1. A record that has an effect on money, tax or stock is only added, never changed. Triggers enforce it.
2. What may change after a bill is final (paid amount, cancelled) is in its own table.
3. A summary table can always be rebuilt from the records behind it. `Check my data` compares them.
4. One transaction writes the change, the journal, the stock, the audit row and the outbox row.
   The outbox row points to the audit row, which holds the content, so a change is stored once.
5. Lists use the last row seen, not page numbers, so row 100,000 is as quick as row 1.

## Outline for later releases

| Release | Table groups |
|---|---|
| R5 Orders and online selling | reservations, shipments, shipment_items, returns, channels, integrations, integration_events, webhooks, jobs, gateway settlements |
| R6 Growth | leads, opportunities, activities, tasks, segments, consents, campaigns, campaign_recipients, message_templates, messages, message_credit_ledger, loyalty_ledger, coupons, automation_rules, automation_runs, boms, bom_items, production_orders, subscriptions, projects, visits, territories |
| R7 Compliance and AI | gst_return_periods, gstr2b_lines, provider_replies, ai_suggestions (a suggestion is never a posted record) |
| R8 Public release | plans, plan_usage, support_grants |
