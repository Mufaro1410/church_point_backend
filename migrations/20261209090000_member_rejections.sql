-- A record of every request a church declined: who, when, by whom and why.
-- Rejecting a member still releases them from the church (they can apply again), so this list is how the church keeps the record
-- and can approve someone again if the rejection was a mistake. Nothing here is deleted.

create table if not exists public.member_rejections (
    id          uuid primary key default gen_random_uuid(),
    foc_id      uuid not null references public.foc_profile(id) on delete cascade,
    member_id   uuid references public.member_profiles(id) on delete set null,
    first_name  text,
    last_name   text,
    email       text,
    phone       text,
    reason      text,
    rejected_by uuid references public.member_profiles(id) on delete set null,
    rejected_at timestamptz not null default now(),
    reversed_at timestamptz,
    reversed_by uuid references public.member_profiles(id) on delete set null
);
create index if not exists member_rejections_foc_idx on public.member_rejections (foc_id, rejected_at desc);
create index if not exists member_rejections_member_idx on public.member_rejections (member_id);

alter table public.member_rejections enable row level security;
revoke all on public.member_rejections from anon, authenticated;
