-- Schema shared with the Python/SQLAlchemy version (Alembic 0001 + 0002).
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS accounts (
    id INTEGER NOT NULL,
    source VARCHAR(16) NOT NULL,
    login VARCHAR(32),
    server VARCHAR(128),
    broker VARCHAR(128),
    name VARCHAR(128) NOT NULL,
    currency VARCHAR(8) NOT NULL,
    leverage INTEGER,
    utc_offset_sec INTEGER NOT NULL,
    margin_mode VARCHAR(16),
    trade_mode VARCHAR(16),
    balance FLOAT,
    equity FLOAT,
    ea_seen_at DATETIME,
    last_sync_at DATETIME,
    created_at DATETIME NOT NULL,
    kind VARCHAR(16),
    hidden_at DATETIME,
    archived_at DATETIME,
    challenge VARCHAR(64),
    initial_balance FLOAT,
    target_pct FLOAT,
    max_dd_pct FLOAT,
    daily_dd_pct FLOAT,
    dd_mode VARCHAR(8),
    consistency_pct FLOAT,
    min_days INTEGER,
    phase_started_at DATETIME,
    profit_split_pct FLOAT,
    challenge_cost FLOAT,
    max_positions INTEGER,
    news_minutes INTEGER,
    weekend_rule BOOLEAN,
    PRIMARY KEY (id),
    CONSTRAINT uq_accounts_source_login_server UNIQUE (source, login, server)
);

CREATE TABLE IF NOT EXISTS challenge_attempts (
    id INTEGER NOT NULL,
    account_id INTEGER NOT NULL,
    phase VARCHAR(16) NOT NULL,
    started_at DATETIME,
    ended_at DATETIME NOT NULL,
    result VARCHAR(8) NOT NULL,
    balance FLOAT,
    PRIMARY KEY (id)
);

CREATE TABLE IF NOT EXISTS ai_reports (
    id INTEGER NOT NULL,
    created_at DATETIME NOT NULL,
    kind VARCHAR(16) NOT NULL,
    symbol VARCHAR(64),
    period_start DATE,
    period_end DATE,
    title VARCHAR(256) NOT NULL,
    summary TEXT NOT NULL,
    content JSON NOT NULL,
    source VARCHAR(32) NOT NULL,
    PRIMARY KEY (id)
);
CREATE INDEX IF NOT EXISTS ix_ai_reports_created_at ON ai_reports (created_at);

CREATE TABLE IF NOT EXISTS day_notes (
    id INTEGER NOT NULL,
    date DATE NOT NULL,
    pre_session_plan TEXT,
    post_session_review TEXT,
    mood VARCHAR(32),
    rules_followed BOOLEAN,
    updated_at DATETIME NOT NULL,
    PRIMARY KEY (id),
    CONSTRAINT uq_day_notes_date UNIQUE (date)
);

CREATE TABLE IF NOT EXISTS settings (
    key VARCHAR(64) NOT NULL,
    value JSON NOT NULL,
    PRIMARY KEY (key)
);

CREATE TABLE IF NOT EXISTS tags (
    id INTEGER NOT NULL,
    category VARCHAR(16) NOT NULL,
    name VARCHAR(64) NOT NULL,
    PRIMARY KEY (id),
    CONSTRAINT uq_tags_category_name UNIQUE (category, name)
);

CREATE TABLE IF NOT EXISTS cash_flows (
    id INTEGER NOT NULL,
    account_id INTEGER NOT NULL,
    ticket INTEGER NOT NULL,
    time DATETIME NOT NULL,
    amount FLOAT NOT NULL,
    type VARCHAR(32) NOT NULL,
    comment VARCHAR(256),
    PRIMARY KEY (id),
    CONSTRAINT uq_cash_flows_account_ticket UNIQUE (account_id, ticket),
    FOREIGN KEY (account_id) REFERENCES accounts (id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS deals (
    id INTEGER NOT NULL,
    account_id INTEGER NOT NULL,
    ticket INTEGER NOT NULL,
    "order" INTEGER,
    position_id INTEGER,
    time DATETIME NOT NULL,
    time_msc INTEGER NOT NULL,
    type VARCHAR(32) NOT NULL,
    entry VARCHAR(8) NOT NULL,
    symbol VARCHAR(64),
    volume FLOAT NOT NULL,
    price FLOAT NOT NULL,
    sl FLOAT,
    tp FLOAT,
    commission FLOAT NOT NULL,
    fee FLOAT NOT NULL,
    swap FLOAT NOT NULL,
    profit FLOAT NOT NULL,
    reason VARCHAR(32),
    magic INTEGER,
    comment VARCHAR(256),
    PRIMARY KEY (id),
    CONSTRAINT uq_deals_account_ticket UNIQUE (account_id, ticket),
    FOREIGN KEY (account_id) REFERENCES accounts (id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS ix_deals_account_id ON deals (account_id);
CREATE INDEX IF NOT EXISTS ix_deals_position_id ON deals (position_id);

CREATE TABLE IF NOT EXISTS position_excursions (
    id INTEGER NOT NULL,
    account_id INTEGER NOT NULL,
    position_id INTEGER NOT NULL,
    high FLOAT NOT NULL,
    low FLOAT NOT NULL,
    PRIMARY KEY (id),
    CONSTRAINT uq_position_excursions_account_position UNIQUE (account_id, position_id),
    FOREIGN KEY (account_id) REFERENCES accounts (id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS position_stops (
    id INTEGER NOT NULL,
    account_id INTEGER NOT NULL,
    position_id INTEGER NOT NULL,
    first_sl FLOAT NOT NULL,
    first_sl_time DATETIME NOT NULL,
    PRIMARY KEY (id),
    CONSTRAINT uq_position_stops_account_position UNIQUE (account_id, position_id),
    FOREIGN KEY (account_id) REFERENCES accounts (id) ON DELETE CASCADE
);

-- A slice of price action around one position, exported by the EA on close:
-- [unix seconds UTC, open, high, low, close] per bar.
CREATE TABLE IF NOT EXISTS position_candles (
    id INTEGER NOT NULL,
    account_id INTEGER NOT NULL,
    position_id INTEGER NOT NULL,
    period VARCHAR(8) NOT NULL,
    candles JSON NOT NULL,
    PRIMARY KEY (id),
    CONSTRAINT uq_position_candles_account_position_period UNIQUE (account_id, position_id, period),
    FOREIGN KEY (account_id) REFERENCES accounts (id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS symbols (
    id INTEGER NOT NULL,
    account_id INTEGER NOT NULL,
    symbol VARCHAR(64) NOT NULL,
    canonical VARCHAR(64) NOT NULL,
    description VARCHAR(256),
    digits INTEGER,
    point FLOAT,
    tick_size FLOAT,
    tick_value FLOAT,
    contract_size FLOAT,
    base_ccy VARCHAR(16),
    profit_ccy VARCHAR(16),
    asset_class VARCHAR(32),
    PRIMARY KEY (id),
    CONSTRAINT uq_symbols_account_symbol UNIQUE (account_id, symbol),
    FOREIGN KEY (account_id) REFERENCES accounts (id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS trades (
    id INTEGER NOT NULL,
    account_id INTEGER NOT NULL,
    source VARCHAR(16) NOT NULL,
    position_id INTEGER,
    leg INTEGER NOT NULL,
    symbol VARCHAR(64) NOT NULL,
    instrument VARCHAR(64) NOT NULL,
    direction VARCHAR(8) NOT NULL,
    status VARCHAR(8) NOT NULL,
    volume FLOAT NOT NULL,
    open_time DATETIME NOT NULL,
    close_time DATETIME,
    entry_price FLOAT NOT NULL,
    exit_price FLOAT,
    initial_sl FLOAT,
    initial_tp FLOAT,
    final_sl FLOAT,
    final_tp FLOAT,
    close_reason VARCHAR(16),
    commission FLOAT NOT NULL,
    swap FLOAT NOT NULL,
    gross_pnl FLOAT NOT NULL,
    net_pnl FLOAT NOT NULL,
    floating_pnl FLOAT,
    r_multiple FLOAT,
    points FLOAT,
    mfe_points FLOAT,
    mae_points FLOAT,
    holding_seconds INTEGER,
    session VARCHAR(16),
    created_at DATETIME NOT NULL,
    updated_at DATETIME NOT NULL,
    risk_sl FLOAT,
    sl_source VARCHAR(8),
    sl_delay_seconds INTEGER,
    PRIMARY KEY (id),
    CONSTRAINT uq_trades_account_position_leg UNIQUE (account_id, position_id, leg),
    FOREIGN KEY (account_id) REFERENCES accounts (id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS ix_trades_account_id ON trades (account_id);
CREATE INDEX IF NOT EXISTS ix_trades_close_time ON trades (close_time);
CREATE INDEX IF NOT EXISTS ix_trades_instrument ON trades (instrument);
CREATE INDEX IF NOT EXISTS ix_trades_open_time ON trades (open_time);

CREATE TABLE IF NOT EXISTS screenshots (
    id INTEGER NOT NULL,
    trade_id INTEGER NOT NULL,
    filename VARCHAR(256) NOT NULL,
    caption VARCHAR(512),
    created_at DATETIME NOT NULL,
    PRIMARY KEY (id),
    FOREIGN KEY (trade_id) REFERENCES trades (id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS ix_screenshots_trade_id ON screenshots (trade_id);

-- The economic calendar is cached locally: the prop news rule needs past
-- events long after the weekly feed has moved on.
CREATE TABLE IF NOT EXISTS news_events (
    id INTEGER NOT NULL,
    title VARCHAR(256) NOT NULL,
    country VARCHAR(8) NOT NULL,
    impact VARCHAR(16) NOT NULL,
    time DATETIME NOT NULL,
    forecast VARCHAR(32),
    previous VARCHAR(32),
    actual VARCHAR(32),
    details TEXT,
    notified_at DATETIME,
    fetched_at DATETIME NOT NULL,
    PRIMARY KEY (id),
    CONSTRAINT uq_news_events_title_country_time UNIQUE (title, country, time)
);
CREATE INDEX IF NOT EXISTS ix_news_events_time ON news_events (time);

CREATE TABLE IF NOT EXISTS news_state (
    key VARCHAR(32) NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (key)
);

CREATE TABLE IF NOT EXISTS trade_journal (
    trade_id INTEGER NOT NULL,
    setup VARCHAR(64),
    emotions JSON NOT NULL,
    mistakes JSON NOT NULL,
    notes TEXT,
    rating INTEGER,
    followed_plan BOOLEAN,
    ai_feedback TEXT,
    ai_feedback_at DATETIME,
    updated_at DATETIME NOT NULL,
    PRIMARY KEY (trade_id),
    FOREIGN KEY (trade_id) REFERENCES trades (id) ON DELETE CASCADE
);
