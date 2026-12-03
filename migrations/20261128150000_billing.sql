-- Manual billing: a price per church, a trial, and the payments you record by hand.
-- Amounts are kept in USD. A payment made in another currency also keeps the amount paid and the rate used
-- (rate = units of that currency per 1 USD).
alter table public.foc_profile add column if not exists created_at timestamptz not null default now();

create table if not exists public.church_billing (
    foc_id       uuid primary key references public.foc_profile(id) on delete cascade,
    price_usd    numeric(10,2) not null default 20 check (price_usd >= 0),
    trial_ends_on date,
    notes        text,
    updated_at   timestamptz not null default now()
);

create table if not exists public.billing_payment (
    id           uuid primary key default gen_random_uuid(),
    foc_id       uuid not null references public.foc_profile(id),
    months       int not null check (months between 1 and 36),
    amount_usd   numeric(12,2) not null check (amount_usd > 0),
    currency     text not null default 'USD',
    amount_local numeric(14,2),
    rate         numeric(14,6),
    method       text,
    reference    text,
    received_on  date not null default ((now() at time zone 'Africa/Harare')::date),
    note         text,
    recorded_by  text,
    voided_at    timestamptz,
    void_reason  text,
    created_at   timestamptz not null default now()
);
create index if not exists billing_payment_foc_idx on public.billing_payment (foc_id, received_on desc);

-- Where each church stands. The trial is 30 days from sign-up unless you set a date; $20 a month unless you set a price.
-- Payments are never deleted: a wrong one is voided and stops counting.
create or replace view public.church_billing_status as
with t as (
    select f.id as foc_id, f.status,
           coalesce(b.price_usd, 20)::numeric(10,2) as price_usd,
           coalesce(b.trial_ends_on, (f.created_at at time zone 'Africa/Harare')::date + 30) as trial_ends_on,
           coalesce((select sum(p.months) from public.billing_payment p where p.foc_id = f.id and p.voided_at is null), 0)::int as paid_months,
           (now() at time zone 'Africa/Harare')::date as today
      from public.foc_profile f
      left join public.church_billing b on b.foc_id = f.id
), m as (
    select t.*,
           case when today <= trial_ends_on then 0
                else (extract(year from age(today, trial_ends_on)) * 12 + extract(month from age(today, trial_ends_on)))::int
                     + case when extract(day from age(today, trial_ends_on)) > 0 then 1 else 0 end
           end as months_due
      from t
)
select foc_id, status, price_usd, trial_ends_on, paid_months, months_due,
       (trial_ends_on + make_interval(months => paid_months))::date as paid_through,
       greatest(months_due - paid_months, 0) as months_owed,
       (greatest(months_due - paid_months, 0) * price_usd)::numeric(12,2) as balance_usd,
       case when status = 'pending' then 'n/a'
            when today <= trial_ends_on then 'trial'
            when months_due > paid_months then 'due'
            else 'paid' end as state,
       case when status <> 'pending' and today > trial_ends_on and months_due > paid_months
            then greatest(today - (trial_ends_on + make_interval(months => paid_months))::date, 0) else 0 end as days_late
  from m;

-- Only the backend reads these; keep them away from the public API.
alter table public.church_billing enable row level security;
alter table public.billing_payment enable row level security;
do $$
begin
    if exists (select 1 from pg_roles where rolname = 'anon') then
        execute 'revoke all on public.church_billing_status from anon';
    end if;
    if exists (select 1 from pg_roles where rolname = 'authenticated') then
        execute 'revoke all on public.church_billing_status from authenticated';
    end if;
end $$;
