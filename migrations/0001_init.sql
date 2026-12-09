CREATE TABLE users (
  id TEXT PRIMARY KEY,
  ts INTEGER NOT NULL,           -- unix ms
  ver TEXT NOT NULL,             -- client version, e.g. 0.0.1
  target TEXT NOT NULL           -- client target triple, e.g. x86_64-pc-windows-msvc
);
CREATE INDEX idx_users_ts ON users(ts);

CREATE TABLE daily (
  day INTEGER PRIMARY KEY,
  dau INTEGER NOT NULL,
  ccu_end INTEGER NOT NULL   -- active in the last hour, at 23:59 UTC
);
