-- CS2 Coach — base de datos comunitaria (Supabase)
-- Una fila = una partida (10 jugadores empaquetados y comprimidos, ~630 bytes, sin SteamID ni nombres).
-- La app solo puede AÑADIR. Leer solo se puede con la contraseña de la base de datos (administrador).

drop table if exists public.jugadores_partida;

create table if not exists public.partidas (
  id          uuid primary key default gen_random_uuid(),
  partida     text not null unique check (length(partida) = 64),   -- sha256 del id de partida
  subido_por  text not null check (length(subido_por) = 64),       -- sha256 de quien la sube
  mapa        text not null check (length(mapa) <= 40),
  fecha       timestamptz not null,
  rondas      smallint not null check (rondas between 1 and 60),
  version     text not null check (length(version) <= 10),
  datos       bytea not null check (octet_length(datos) between 16 and 4000),
  creado      timestamptz not null default now()
);

alter table public.partidas enable row level security;

drop policy if exists "anon inserta" on public.partidas;
create policy "anon inserta" on public.partidas for insert to anon with check (creado > now() - interval '5 minutes');

revoke all on public.partidas from anon, authenticated;
grant usage on schema public to anon;
grant insert on public.partidas to anon;

-- Recursos públicos de solo lectura (mallas de mapas comprimidas, calibración). Solo el administrador escribe.
create table if not exists public.recursos (
  nombre      text primary key,
  version     text not null,
  datos       bytea not null,
  actualizado timestamptz not null default now()
);
alter table public.recursos enable row level security;
drop policy if exists "anon lee recursos" on public.recursos;
create policy "anon lee recursos" on public.recursos for select to anon using (true);
revoke all on public.recursos from anon, authenticated;
grant select on public.recursos to anon;

-- Aportes repetidos: si una partida ya la subió otro (409), solo se apunta quién más la aportó (dos códigos anónimos),
-- para contar personas sin guardar la partida dos veces.
create table if not exists public.aportes (
  partida     text not null check (length(partida) = 64),
  subido_por  text not null check (length(subido_por) = 64),
  primary key (partida, subido_por)
);
alter table public.aportes enable row level security;
drop policy if exists "anon apunta aporte" on public.aportes;
create policy "anon apunta aporte" on public.aportes for insert to anon with check (true);
revoke all on public.aportes from anon, authenticated;
grant insert on public.aportes to anon;

-- 17-dic: datos por ronda (economía de cada lado + defensa CT por spawn), JSON comprimido con zlib.
alter table public.partidas add column if not exists detalle_rondas bytea check (detalle_rondas is null or octet_length(detalle_rondas) <= 12000);

-- 17-dic: recorridos (29-dic: formato TRY3, posición ~10 cm y mira ~1,2° de media; antes TRY2) en Storage privado, un archivo por partida.
-- Desde la versión siguiente a la 1.4.3 la app ya no los sube: se quedan en cada PC y en detalle_rondas va un resumen (rc.mv).
-- La app solo puede SUBIR archivos nuevos (no leer, ni cambiar, ni borrar). Solo el administrador los lee.
insert into storage.buckets (id, name, public, file_size_limit) values ('trayectorias', 'trayectorias', false, 400000)
  on conflict (id) do update set public = false, file_size_limit = 400000;
drop policy if exists "anon sube trayectorias" on storage.objects;
create policy "anon sube trayectorias" on storage.objects for insert to anon
  with check (bucket_id = 'trayectorias' and name ~ '^[0-9a-f]{64}\.tray$');

-- 29-dic: seudónimo por jugador (mismo orden que `datos`), para juntar las partidas de una misma persona sin saber quién es.
-- La app manda una huella del SteamID, que se podría adivinar probando todos los SteamID. Por eso nunca se guarda: antes de
-- insertar se pasa por una clave secreta que solo existe en esta base y se queda en 6 bytes por jugador.
create schema if not exists privado;
revoke all on schema privado from public, anon, authenticated;
create table if not exists privado.clave (uno boolean primary key default true check (uno), valor bytea not null);
insert into privado.clave (valor) values (decode(replace(gen_random_uuid()::text || gen_random_uuid()::text, '-', ''), 'hex')) on conflict do nothing;
alter table privado.clave enable row level security;
revoke all on privado.clave from public, anon, authenticated;
alter table public.partidas add column if not exists jugadores bytea;

create or replace function privado.seudonimiza() returns trigger language plpgsql security definer set search_path = '' as $$
declare k bytea; r bytea := ''::bytea; n int := coalesce(pg_catalog.octet_length(new.jugadores), 0);
begin
  if n = 0 or n % 16 <> 0 or n > 320 then new.jugadores := null; return new; end if;
  select valor into strict k from privado.clave;
  for i in 0 .. n / 16 - 1 loop
    r := r || pg_catalog.substring(pg_catalog.sha256(k || pg_catalog.substring(new.jugadores, i * 16 + 1, 16)), 1, 6);
  end loop;
  new.jugadores := r;
  return new;
end $$;
revoke all on function privado.seudonimiza() from public, anon, authenticated;
drop trigger if exists seudonimiza on public.partidas;
create trigger seudonimiza before insert on public.partidas for each row execute function privado.seudonimiza();
