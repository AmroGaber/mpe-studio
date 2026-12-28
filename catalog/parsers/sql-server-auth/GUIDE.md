# SQL Server Authentication

Sample community parser for Microsoft SQL Server application log messages that record login success or failure.

## Collection

- Log source type: Microsoft SQL Server
- Typical collection: Windows Application event log, or SQL Server audit forwarded as syslog
- Confirm the message contains `SORC=MSSQLSERVER` and `EVID=17055`

## Fields

| Tag | Meaning |
| --- | --- |
| `dname` | SQL Server host |
| `tag1` | SQL message id (`18453` success, `18456` failure) |
| `login` | Account that attempted the login |

## Test

Paste the sample log into MPE Studio and run Test. A successful login should classify as `MS-AppLog Msg 18453: Successful Authentication`.
