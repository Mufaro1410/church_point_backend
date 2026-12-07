-- Asset register: what the church owns, where it is, who looks after it, and what happened to it.
-- Assets are never deleted. They are marked disposed with a date and a reason, and every change is kept in asset_history.

create table if not exists public.assets (
    id              uuid primary key default gen_random_uuid(),
    foc_id          uuid not null references public.foc_profile(id) on delete cascade,
    asset_no        integer not null,                      -- the number on the label, shown as A-0001
    name            text not null,
    category        text not null default 'other'
                    check (category in ('equipment','furniture','vehicle','electronics','instruments','property','other')),
    description     text,
    location        text,
    custodian_id    uuid references public.member_profiles(id) on delete set null,
    acquired_on     date,
    cost            numeric(14,2) check (cost is null or cost >= 0),
    currency_id     uuid references public.currencies(id) on delete restrict,
    serial_no       text,
    condition       text not null default 'good' check (condition in ('new','good','fair','poor')),
    status          text not null default 'in_use' check (status in ('in_use','in_storage','under_repair','lost','disposed')),
    photo_url       text,
    note            text,
    disposed_on     date,
    disposal_reason text,
    created_by      uuid references public.member_profiles(id) on delete set null,
    created_at      timestamptz not null default now(),
    updated_at      timestamptz not null default now(),
    unique (foc_id, asset_no),
    check (cost is null or currency_id is not null),
    check ((status = 'disposed') = (disposed_on is not null)),
    check (status <> 'disposed' or disposal_reason is not null)
);
create index if not exists assets_foc_idx on public.assets (foc_id, status);
create index if not exists assets_custodian_idx on public.assets (custodian_id);

create table if not exists public.asset_history (
    id          uuid primary key default gen_random_uuid(),
    foc_id      uuid not null references public.foc_profile(id) on delete cascade,
    asset_id    uuid not null references public.assets(id) on delete cascade,
    action      text not null,
    detail      text,
    changed_by  uuid references public.member_profiles(id) on delete set null,
    created_at  timestamptz not null default now()
);
create index if not exists asset_history_idx on public.asset_history (asset_id, created_at desc);

alter table public.assets enable row level security;
alter table public.asset_history enable row level security;
revoke all on public.assets from anon, authenticated;
revoke all on public.asset_history from anon, authenticated;
