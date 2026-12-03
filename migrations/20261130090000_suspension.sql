-- Why a church was suspended, and when. A suspension that is not about unpaid fees pauses billing:
-- no months are charged while it lasts, and the paid-through date moves out by the days paused.
alter table public.foc_profile add column if not exists suspended_for text check (suspended_for in ('nonpayment', 'other'));
alter table public.foc_profile add column if not exists suspended_at timestamptz;
update public.foc_profile set suspended_for = 'nonpayment', suspended_at = coalesce(reviewed_at, now())
 where status = 'suspended' and suspended_for is null;

create or replace view public.church_billing_status as
with t as (
    select f.id as foc_id, f.status,
           (f.status = 'suspended' and f.suspended_for = 'other') as paused,
           coalesce(b.price_usd, 20)::numeric(10,2) as price_usd,
           coalesce(b.trial_ends_on, (f.created_at at time zone 'Africa/Harare')::date + 30) as trial_ends_on,
           coalesce((select sum(p.months) from public.billing_payment p where p.foc_id = f.id and p.voided_at is null), 0)::int as paid_months,
           case when f.status = 'suspended' and f.suspended_for = 'other'
                then (coalesce(f.suspended_at, now()) at time zone 'Africa/Harare')::date
                else (now() at time zone 'Africa/Harare')::date end as today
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
            when paused then 'paused'
            when today <= trial_ends_on then 'trial'
            when months_due > paid_months then 'due'
            else 'paid' end as state,
       case when status <> 'pending' and not paused and today > trial_ends_on and months_due > paid_months
            then greatest(today - (trial_ends_on + make_interval(months => paid_months))::date, 0) else 0 end as days_late
  from m;

do $$
begin
    if exists (select 1 from pg_roles where rolname = 'anon') then
        execute 'revoke all on public.church_billing_status from anon';
    end if;
    if exists (select 1 from pg_roles where rolname = 'authenticated') then
        execute 'revoke all on public.church_billing_status from authenticated';
    end if;
end $$;
