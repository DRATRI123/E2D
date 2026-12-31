# Database design

- `migrations/sqlite/`: the real tables. `0001_core.sql` is R1, `0002_daily_billing.sql` adds R2, `0003_purchases_books.sql` adds R3. `0004_team_sync.sql` adds R4. A new step runs in one transaction after an automatic copy of the file. `0001` to `0003` are on phones since version 0.3.0 and must never change.
- `crates/sync/src/tables.rs`: which tables travel between devices and how each column behaves when two people change it. A test fails when a table has no rule.
- PostgreSQL gets the same tables, with `org_id` on every table and row-level security.

## Rules used everywhere

1. A record that has an effect on money, tax or stock is only added, never changed. Triggers enforce it.
2. What may change after a bill is final (paid amount, cancelled) is in its own table.
3. A summary table can always be rebuilt from the records behind it. `Check my data` compares them.
4. One transaction writes the change, the journal, the stock, the audit row and, when the business is
   connected with a server, the outbox row with every row that was added or changed.
5. Lists use the last row seen, not page numbers, so row 100,000 is as quick as row 1.

## Outline for later releases

| Release | Table groups |
|---|---|
| R5 Orders and online selling | reservations, shipments, shipment_items, returns, channels, integrations, integration_events, webhooks, jobs, gateway settlements |
| R6 Growth | leads, opportunities, activities, tasks, segments, consents, campaigns, campaign_recipients, message_templates, messages, message_credit_ledger, loyalty_ledger, coupons, automation_rules, automation_runs, boms, bom_items, production_orders, subscriptions, projects, visits, territories |
| R7 Compliance and AI | gst_return_periods, gstr2b_lines, provider_replies, ai_suggestions (a suggestion is never a posted record) |
| R8 Public release | plans, plan_usage, support_grants |
