# Privacy settings for gateway logs

## Configuration contract

| JSON field | Type and default | Environment override |
| --- | --- | --- |
| `proxy.log_body_enabled` | Boolean, defaults to `false` | `ABV_LOG_BODY_ENABLED` accepts `true` or `1` to enable capture and treats other values as disabled. |
| `proxy.log_retention.max_age_days` | Integer from 1 to 3650. Fresh configurations default to 7 days. | `ABV_LOG_RETENTION_DAYS` accepts the same range. An invalid value uses 7 days. |

The environment takes precedence over the file when an override is present. Saving the settings in the UI changes the file. The gateway reads the capture setting at each database write and reads the retention period at each cleanup. Existing configurations keep the stored `max_age_days` value, including the old 30-day default when it was already saved. Retention by age was previously inactive. The separate legacy field `proxy.experimental.log_retention_days` does not control these tables. Request logs continue to honor their existing row and storage caps.

## Data inventory

| Data | Location under the local data directory | Retention |
| --- | --- | --- |
| Request metadata, including method, path, timing, account identifier and token counts | `proxy_logs.db` → `request_logs` | Shared age limit, plus row and storage caps. |
| Request, upstream request and response payloads | `proxy_logs.db` → `request_logs` | Omitted from new writes by default. When capture is enabled, the stored payloads are redacted and use the same limits as request metadata. |
| Client IP, method, status, timing and access decision | `security.db` → `ip_access_logs` | Shared age limit. |
| Per-token usage records, including source IP, model, counts and result status | `user_tokens.db` → `token_usage_logs` | Shared age limit. |

The monitor expires rows on startup and then hourly in desktop and headless operation. Expiration uses request timestamps. Historic usage reports and charts may consequently show less history. User token records, cumulative counters, settings, account credentials and aggregate model statistics have their existing lifecycles.

Body capture also controls detailed gateway error text and request and upstream headers in new records. With capture off, request records keep a generic error status and numeric timing headers. With capture on, redaction covers recognized credential fields, common API key formats, Bearer tokens and email addresses inside payloads. Free-text redaction is best effort. Debug trace files have a separate setting and lifecycle. Previously recorded payloads age out with their rows.

## Upgrade and rollback

If preserving prior log history matters, stop the gateway and back up the three SQLite databases and their sidecars before starting the updated version. Expiration deletes records and a version rollback alone cannot restore them. Restore a backup only with both gateway versions stopped. The database schema is compatible with the previous version.
