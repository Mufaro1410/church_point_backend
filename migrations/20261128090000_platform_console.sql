-- Platform console: who may run Church Point itself, and a record of what they did.
create table if not exists public.platform_staff (
    user_id    uuid primary key,
    email      text not null unique,
    name       text,
    role       text not null check (role in ('owner', 'support')),
    active     boolean not null default true,
    created_at timestamptz not null default now()
);

create table if not exists public.platform_audit (
    id          bigserial primary key,
    actor_id    uuid,
    actor_email text,
    action      text not null,
    target_type text,
    target_id   text,
    details     jsonb not null default '{}'::jsonb,
    created_at  timestamptz not null default now()
);
create index if not exists platform_audit_created_idx on public.platform_audit (created_at desc);

alter table public.foc_profile add column if not exists review_note text;
alter table public.foc_profile add column if not exists reviewed_at timestamptz;

-- Only the backend reads these; keep them away from the public API.
alter table public.platform_staff enable row level security;
alter table public.platform_audit enable row level security;
