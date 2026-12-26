// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;
using System.Collections.Generic;
using System.Linq;
using Abyssal.Bridge;
using Abyssal.Compat;
using FarseerPhysics;
using FarseerPhysics.Dynamics;
using Microsoft.Xna.Framework;
using Voronoi2;

namespace Voronoi2
{
    /// <summary>A side of a cell of the level's rock, in pixels.</summary>
    public class GraphEdge
    {
        public Vector2 Point1, Point2;
        /// <summary>Whether water is on its other side.</summary>
        public bool IsSolid;
        public VoronoiCell? Cell1, Cell2;
        public Vector2 Center => (Point1 + Point2) / 2.0f;
    }

    /// <summary>A piece of the level's rock.</summary>
    public class VoronoiCell
    {
        public List<GraphEdge> Edges = [];
        public Vector2 Translation;
        private Vector2? middle;
        public Vector2 Center => Translation
            + (middle ??= Edges.Count == 0 ? Vector2.Zero : Edges.Aggregate(Vector2.Zero, (sum, e) => sum + e.Center) / Edges.Count);

        public bool IsPointInside(Vector2 point)
        {
            var inside = false;
            var at = point - Translation;
            foreach (var e in Edges)
            {
                var (a, b) = (e.Point1, e.Point2);
                if (a.Y > at.Y != b.Y > at.Y && at.X < (b.X - a.X) * (at.Y - a.Y) / (b.Y - a.Y) + a.X) { inside = !inside; }
            }
            return inside;
        }
    }
}

namespace Barotrauma.RuinGeneration
{
    public class Ruin
    {
        public Rectangle Area { get; internal init; }
        public Submarine? Submarine { get; internal init; }
    }
}

namespace Barotrauma
{
    public class LevelObjectPrefab(string identifier)
    {
        public readonly Identifier Identifier = identifier.ToIdentifier();
        public string Name => Identifier.Value;
    }

    /// <summary>Something that grows or lies in the level.</summary>
    public class LevelObject : ISpatialEntity
    {
        public readonly LevelObjectPrefab Prefab;
        public Vector3 Position { get; }
        Vector2 ISpatialEntity.Position => new(Position.X, Position.Y);
        public Vector2 WorldPosition => new(Position.X, Position.Y);
        public Vector2 SimPosition => ConvertUnits.ToSimUnits(WorldPosition);
        public Submarine? Submarine => null;
        public float Rotation { get; }
        public float Scale { get; }

        internal LevelObject(object?[] of) => (Prefab, Position, Rotation, Scale) =
            (new(Sim.Text(of[0])), new(Sim.Point(of[1]), Sim.Number(of[2])), Sim.Number(of[3]), Sim.Number(of[4]));
    }

    public class LevelObjectManager : Entity
    {
        private List<LevelObject>? all;
        public IEnumerable<LevelObject> GetAllObjects() => all ??= Level.Pieces("objects").Select(o => new LevelObject(o)).ToList();
        public IEnumerable<LevelObject> GetAllObjects(Vector2 worldPosition, float radius) =>
            GetAllObjects().Where(o => Vector2.DistanceSquared(new(o.Position.X, o.Position.Y), worldPosition) <= radius * radius);
    }

    /// <summary>Rock that is not part of the level's cells: floating ice, the sea floor.</summary>
    public class LevelWall
    {
        private readonly Vector2 at;
        private readonly float rotation;

        internal LevelWall(object?[] of)
        {
            (at, rotation) = (Sim.Point(of[0]), Sim.Number(of[1]));
            Cells = Level.CellsOf(of[2]);
            Body = new() { Position = ConvertUnits.ToSimUnits(at), UserData = this };
        }

        public Body Body { get; }
        /// <summary>How far it swings; the simulation moves it.</summary>
        public Vector2 MoveAmount => Vector2.Zero;
        public List<VoronoiCell> Cells { get; }
        public Matrix GetTransform() => Matrix.CreateRotationZ(rotation) * Matrix.CreateTranslation(at.X, at.Y, 0.0f);
    }

    /// <summary>The level of the round, as the simulation has built it. Its rock stays: it is asked for once.</summary>
    public class Level : Entity
    {
        [Flags]
        public enum PositionType
        {
            None = 0, MainPath = 0x1, SidePath = 0x2, Cave = 0x4, Ruin = 0x8, Wreck = 0x10, BeaconStation = 0x20, Abyss = 0x40,
            AbyssCave = 0x80, Outpost = 0x100,
        }
        public enum TunnelType { MainPath, SidePath, Cave }

        public struct InterestingPosition
        {
            public Point Position;
            public readonly PositionType PositionType;
            public bool IsValid;
            public Submarine? Submarine;
            public RuinGeneration.Ruin? Ruin;
            public Cave? Cave;

            public InterestingPosition(Point position, PositionType positionType, Submarine? submarine = null, bool isValid = true) =>
                (Position, PositionType, Submarine, IsValid) = (position, positionType, submarine, isValid);
        }

        public class Tunnel
        {
            public readonly Tunnel? ParentTunnel;
            public readonly int MinWidth;
            public readonly TunnelType Type;
            public List<Point> Nodes { get; }
            public List<VoronoiCell> Cells { get; } = [];

            public Tunnel(TunnelType type, List<Point> nodes, int minWidth, Tunnel? parentTunnel) =>
                (Type, Nodes, MinWidth, ParentTunnel) = (type, nodes, minWidth, parentTunnel);
        }

        public class Cave
        {
            public Rectangle Area;
            public readonly List<Tunnel> Tunnels = [];
            public Point StartPos, EndPos;
            public readonly bool IsAbyssCave;

            internal Cave(object?[] of) => (Area, StartPos, EndPos, IsAbyssCave) =
                (Sim.Box(of[0]), Sim.Point(of[1]).ToPoint(), Sim.Point(of[2]).ToPoint(), Sim.Flag(of[3]));
        }

        public const float ExitDistance = 6000.0f;

        private static Level? level;
        private List<VoronoiCell>? cells;
        private List<Tunnel>? tunnels;
        private List<Cave>? caves;
        private List<InterestingPosition>? places;

        public static Level? Loaded => Sim.Flag(Sim.Ask("level.there")) ? level ??= new() : null;
        internal static void Forget() => level = null;

        internal static IEnumerable<object?[]> Pieces(string what) => (Sim.Ask($"level.{what}") as object?[] ?? []).OfType<object?[]>();
        // The simulation puts its whole map together for each of these, and none of them changes: each is asked for once.
        private readonly Dictionary<string, object?> known = new();
        private object? Once(string what, string? which = null)
        {
            var key = which ?? what;
            if (!known.TryGetValue(key, out var value)) { known[key] = value = Sim.Ask($"level.{what}", which); }
            return value;
        }
        private Vector2 At(string what) => Sim.Point(Once("point", what));

        /// <summary>Cells as (moved by, corners, which sides are open).</summary>
        internal static List<VoronoiCell> CellsOf(object? value)
        {
            var all = new List<VoronoiCell>();
            foreach (var of in (value as object?[] ?? []).OfType<object?[]>())
            {
                var corners = ((object?[])of[1]!).Select(Sim.Point).ToArray();
                var open = of[2] as object?[] ?? [];
                var cell = new VoronoiCell { Translation = Sim.Point(of[0]) };
                for (var i = 0; i < corners.Length; i++)
                {
                    cell.Edges.Add(new()
                    {
                        Point1 = corners[i], Point2 = corners[(i + 1) % corners.Length], IsSolid = i < open.Length && Sim.Flag(open[i]),
                        Cell1 = cell,
                    });
                }
                all.Add(cell);
            }
            return all;
        }

        public Point Size => At("size").ToPoint();
        public Vector2 StartPosition => At("start");
        public Vector2 EndPosition => At("end");
        public Vector2 StartExitPosition => At("start_exit");
        public Vector2 EndExitPosition => At("end_exit");
        public Rectangle AbyssArea => Sim.Box(Once("abyss"));
        public int AbyssStart => AbyssArea.Bottom;
        public string Seed => Sim.Text(Once("seed"));
        public float Difficulty => Sim.Number(Once("difficulty"));

        public float GetRealWorldDepth(float worldPositionY) => Sim.Number(Sim.Ask("level.depth", worldPositionY));
        public bool IsPositionInsideWall(Vector2 worldPosition) => Sim.Flag(Sim.Ask("level.solid", worldPosition));
        public bool IsPositionWithinBounds(Vector2 position) =>
            position.X >= 0.0f && position.Y >= 0.0f && position.X < Size.X && position.Y < Size.Y;

        public List<VoronoiCell> GetAllCells() => cells ??= CellsOf(Sim.Ask("level.cells"));
        public List<VoronoiCell> GetCells(Vector2 worldPos, int searchDepth = 2)
        {
            var reach = (searchDepth + 1) * 2000.0f;
            return GetAllCells().Where(c => Vector2.DistanceSquared(c.Center, worldPos) <= reach * reach).ToList();
        }
        public List<Tunnel> Tunnels
        {
            get
            {
                if (tunnels is not null) { return tunnels; }
                tunnels = [];
                foreach (var t in Pieces("tunnels"))
                {
                    // (kind, bends, width, number of the one it leaves): that one came before.
                    var nodes = ((object?[])t[1]!).Select(p => Sim.Point(p).ToPoint()).ToList();
                    var parent = t[3] is double of ? tunnels.ElementAtOrDefault((int)of) : null;
                    tunnels.Add(new((TunnelType)(int)Sim.Number(t[0]), nodes, (int)Sim.Number(t[2]), parent));
                }
                return tunnels;
            }
        }
        public List<Cave> Caves => caves ??= Pieces("caves").Select(c =>
        {
            Cave cave = new(c);
            cave.Tunnels.AddRange((c[4] as object?[] ?? []).Select(n => Tunnels.ElementAtOrDefault((int)Sim.Number(n))).OfType<Tunnel>());
            return cave;
        }).ToList();
        public List<InterestingPosition> PositionsOfInterest => places ??= Pieces("places").Select(p =>
            new InterestingPosition(Sim.Point(p[0]).ToPoint(), (PositionType)(int)Sim.Number(p[1]), Submarine.Of(p[3]), Sim.Flag(p[2]))
            {
                Cave = p[4] is double of ? Caves.ElementAtOrDefault((int)of) : null,
            }).ToList();
        // These move.
        public List<LevelWall> ExtraWalls => Pieces("walls").Select(w => new LevelWall(w)).ToList();
        public List<LevelWall> UnsyncedExtraWalls => [];
        public LevelWall? SeaFloor => Pieces("floor").Select(w => new LevelWall(w)).FirstOrDefault();
        public LevelObjectManager LevelObjectManager { get; } = new();

        private static List<Submarine> Those(SubmarineType type) => Submarine.Loaded.Where(s => s.Info.Type == type).ToList();
        public List<Submarine> Wrecks => Those(SubmarineType.Wreck);
        public List<RuinGeneration.Ruin> Ruins => Those(SubmarineType.Ruin).Select(s => new RuinGeneration.Ruin { Submarine = s, Area = s.WorldBorders }).ToList();
        public Submarine? BeaconStation => Those(SubmarineType.BeaconStation).FirstOrDefault();
        private (Submarine? Start, Submarine? End)? outposts;
        private (Submarine? Start, Submarine? End) Outposts =>
            outposts ??= (Submarine.Of(Sim.Ask("level.outpost", false)), Submarine.Of(Sim.Ask("level.outpost", true)));
        public Submarine? StartOutpost => Outposts.Start;
        public Submarine? EndOutpost => Outposts.End;
    }

    public class Structure : MapEntity
    {
        internal Structure(Thing thing) : base(thing) { }

        /// <summary>Walls are not told to mods one by one yet.</summary>
        public static List<Structure> WallList = [];
    }

    // --- what goes on for a while ---

    public abstract class CoroutineStatus
    {
        private sealed class State : CoroutineStatus;

        public static CoroutineStatus Running { get; } = new State();
        public static CoroutineStatus Success { get; } = new State();
        public static CoroutineStatus Failure { get; } = new State();
    }

    public class CoroutineHandle(IEnumerator<CoroutineStatus> steps, string name)
    {
        internal readonly IEnumerator<CoroutineStatus> Steps = steps;
        public readonly string Name = name;
    }

    /// <summary>Functions that go on from one tick to the next.</summary>
    public static class CoroutineManager
    {
        private static readonly List<CoroutineHandle> running = [];

        public static float DeltaTime => 1.0f / 60.0f;
        public static float UnscaledDeltaTime => DeltaTime;

        public static CoroutineHandle StartCoroutine(IEnumerable<CoroutineStatus> func, string name = "")
        {
            CoroutineHandle handle = new(func.GetEnumerator(), name);
            running.Add(handle);
            return handle;
        }
        public static bool IsCoroutineRunning(string name) => running.Exists(c => c.Name == name);
        public static bool IsCoroutineRunning(CoroutineHandle handle) => running.Contains(handle);
        public static void StopCoroutines(string name) => running.RemoveAll(c => c.Name == name);
        public static void StopCoroutines(CoroutineHandle handle) => running.Remove(handle);

        internal static void Update(Action<Action, string> guard)
        {
            foreach (var one in running.ToList())
            {
                var over = true;
                guard(() => over = !one.Steps.MoveNext() || one.Steps.Current != CoroutineStatus.Running, $"the coroutine {one.Name}");
                if (over) { running.Remove(one); }
            }
        }
        internal static void Forget() => running.Clear();
    }
}
