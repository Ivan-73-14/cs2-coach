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

-- 17-dic: recorridos precisos (posición ~15 cm + mira 1°, formato TRY2) en Storage privado, un archivo por partida.
-- La app solo puede SUBIR archivos nuevos (no leer, ni cambiar, ni borrar). Solo el administrador los lee.
insert into storage.buckets (id, name, public, file_size_limit) values ('trayectorias', 'trayectorias', false, 400000)
  on conflict (id) do update set public = false, file_size_limit = 400000;
drop policy if exists "anon sube trayectorias" on storage.objects;
create policy "anon sube trayectorias" on storage.objects for insert to anon
  with check (bucket_id = 'trayectorias' and name ~ '^[0-9a-f]{64}\.tray$');
