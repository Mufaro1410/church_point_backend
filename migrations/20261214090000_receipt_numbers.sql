-- Every income gets a receipt number that runs 1, 2, 3 ... within its own church.
-- Numbers are never reused and never change, so a reprint always shows the same number.
alter table public.incomes add column if not exists receipt_no integer;

-- Existing rows: number them in the order they were recorded, per church.
update public.incomes i set receipt_no = n.rn
  from (select id, row_number() over (partition by foc_id order by created_at, id) as rn from public.incomes) n
 where n.id = i.id and i.receipt_no is null;

create or replace function public.set_receipt_no() returns trigger language plpgsql as $$
begin
  if new.receipt_no is null then
    perform pg_advisory_xact_lock(hashtextextended('receipt:' || new.foc_id::text, 0));
    select coalesce(max(receipt_no), 0) + 1 into new.receipt_no from public.incomes where foc_id = new.foc_id;
  end if;
  return new;
end $$;

drop trigger if exists incomes_receipt_no on public.incomes;
create trigger incomes_receipt_no before insert on public.incomes for each row execute function public.set_receipt_no();

create unique index if not exists incomes_foc_receipt_no on public.incomes (foc_id, receipt_no);
