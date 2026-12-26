-- Biblioteca compartida entre el celular y la PC.
-- Se ejecuta una vez en Supabase > SQL Editor. Repetirlo no borra nada.

create table if not exists public.library_items (
  user_id    uuid        not null default auth.uid() references auth.users (id) on delete cascade,
  kind       text        not null check (kind in ('favorite', 'playlist', 'album', 'artist', 'taste')),
  item_id    text        not null check (length(item_id) between 1 and 300),
  data       jsonb       not null default '{}'::jsonb check (pg_column_size(data) < 2000000),
  -- Desde dónde se guardó por última vez.
  device     text        not null check (device in ('pc', 'celular')),
  -- Lo quitado se marca, no se borra: así el otro equipo se entera.
  deleted    boolean     not null default false,
  updated_at timestamptz not null default now(),
  primary key (user_id, kind, item_id)
);

create index if not exists library_items_cambios on public.library_items (user_id, updated_at);

-- La hora la pone el servidor: los relojes de los equipos pueden no coincidir.
create or replace function public.library_items_hora() returns trigger
language plpgsql set search_path = '' as $$
begin
  new.updated_at := clock_timestamp();
  return new;
end $$;

drop trigger if exists library_items_hora on public.library_items;
create trigger library_items_hora before insert or update on public.library_items
  for each row execute function public.library_items_hora();

-- Cada persona solo ve y cambia lo suyo.
alter table public.library_items enable row level security;
revoke all on public.library_items from anon;
grant select, insert, update, delete on public.library_items to authenticated;

drop policy if exists "cada uno lo suyo" on public.library_items;
create policy "cada uno lo suyo" on public.library_items for all to authenticated
  using ((select auth.uid()) = user_id) with check ((select auth.uid()) = user_id);
