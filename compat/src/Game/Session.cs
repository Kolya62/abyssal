// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;
using System.Collections.Generic;
using System.Linq;
using Abyssal.Bridge;
using Abyssal.Compat;
using Barotrauma.Networking;
using Microsoft.Xna.Framework;
using Microsoft.Xna.Framework.Graphics;

namespace Barotrauma
{
    public class GameMain : Microsoft.Xna.Framework.Game
    {
        /// <summary>This machine as a client of a server; null alone and on a server.</summary>
        public static GameClient? Client;
        private static readonly GameMain instance = new();
        public static readonly GameScreen GameScreen = Screen.Game;
#if CLIENT
        public static readonly Sounds.SoundManager SoundManager = new();
#endif
        public static FarseerPhysics.Dynamics.World World => FarseerPhysics.Dynamics.World.Only;
        private static readonly GameSession session = new();

        public static GameMain Instance => instance;
        /// <summary>Mods run only in rounds, so there is one.</summary>
#if SERVER
        public static GameSession GameSession = session;
        public static GameServer? Server;
#else
        public static GameSession GameSession => session;
#endif
        public static NetworkMember? NetworkMember { get; internal set; }
        public static bool IsMultiplayer => NetworkMember is not null;
        public static bool IsSingleplayer => !IsMultiplayer;
        public bool Paused => Sim.Flag(Sim.Ask("game.paused"));
        public static int GraphicsWidth => (int)Sim.Number(Sim.Ask("gui.width"));
        public static int GraphicsHeight => (int)Sim.Number(Sim.Ask("gui.height"));
    }

    public class SubEditorScreen
    {
        public static bool IsSubEditor() => false;
    }

    public class GameModePreset
    {
        public static GameModePreset PvP = new("pvp".ToIdentifier());
        public readonly Identifier Identifier;

        internal GameModePreset(Identifier identifier) => Identifier = identifier;
    }

    public class GameMode
    {
        internal GameModePreset preset;
        internal GameMode(GameModePreset preset) => this.preset = preset;
        public GameModePreset Preset => preset;
    }

    public class GameSession
    {
        public readonly CrewManager CrewManager = new();
        public GameMode? GameMode;

        public bool IsRunning => Sim.Flag(Sim.Ask("game.running"));
        public Submarine? Submarine => Submarine.MainSub;
        public Level? Level => Level.Loaded;
        /// <summary>The map of a campaign is not told to mods yet.</summary>
        public Map? Map => null;
        /// <summary>Missions are not told to mods yet.</summary>
        public IEnumerable<Mission> Missions => [];
    }

    public class CrewManager
    {
        public ChatBox ChatBox { get; } = new();
        public IEnumerable<Character> GetCharacters() => Character.CharacterList.Where(c => c.TeamID == CharacterTeamType.Team1).ToList();
        public void SetCharacterOrder(Character? character, Order order, bool isNewOrder = true) => Order.Give(character, order);
        public void AddSinglePlayerChatMessage(string senderName, string text, ChatMessageType messageType, Entity? sender) =>
            Sim.Ask("chat", senderName, text, messageType, null, null);
    }

    public class Map
    {
        public List<Location> Locations { get; } = [];
    }

    public class Location
    {
        public void CreateStores(bool force = false) { }
    }

    public class Store { }

    public abstract class Mission
    {
        protected readonly List<Character> characters = [];
    }

    public class AbandonedOutpostMission : Mission { }

    public static class GameSettings
    {
        public struct Config
        {
            public LanguageIdentifier Language;
        }

        private static Config current;
        public static ref readonly Config CurrentConfig => ref current;

        internal static void Load(string language) => current = new() { Language = new(language.ToIdentifier()) };
    }

    public static class Timing
    {
        /// <summary>Seconds since the program began.</summary>
        public static double TotalTime;
    }

    public static class Rand
    {
        public enum RandSync { Unsynced, ServerAndClient }

        private static readonly Random random = new();

        // The streams of the game that all players share are not for mods here: they would come out of step.
        public static float Range(float minimum, float maximum, RandSync sync = RandSync.Unsynced) =>
            (float)Range((double)minimum, maximum, sync);
        public static double Range(double minimum, double maximum, RandSync sync = RandSync.Unsynced) =>
            minimum + random.NextDouble() * (maximum - minimum);
        /// <summary>A whole number below the maximum.</summary>
        public static int Range(int minimum, int maximum, RandSync sync = RandSync.Unsynced) =>
            maximum <= minimum ? minimum : random.Next(minimum, maximum);
    }

    public static class SaveUtil
    {
        /// <summary>The folder mods share for what they write.</summary>
        public static readonly string DefaultSaveFolder = Sim.Text(Sim.Ask("folder.shared"));
        public enum SaveType { Singleplayer, Multiplayer }
        public static string GetSaveFolder(SaveType saveType) => DefaultSaveFolder;
    }

    public static class TextureLoader
    {
        /// <summary>Mods do not draw here: a picture of no size.</summary>
        public static Texture2D FromFile(
            string path, bool compress = true, bool mipmap = false, ContentPackage? contentPackage = null) => new();
    }

    public static class DebugConsole
    {
        public class Command
        {
            internal readonly List<Identifier> Names;
            internal readonly string Help;
            internal readonly Action<string[]>? Run;

            public Command(
                string name, string help, Action<string[]>? onExecute, Func<string[][]>? getValidArgs = null,
                bool isCheat = false) =>
                (Names, Help, Run) = (name.Split('|').ToIdentifiers().ToList(), help, onExecute);
        }

        /// <summary>The commands of mods. Those of the game are not in it.</summary>
        internal static readonly List<Command> commands = [];

        public static void NewMessage(string msg, Color? color = null) => Sim.Ask("log", msg, false);
        public static void ThrowError(string error, Exception? e = null) =>
            Sim.Ask("log", e is null ? error : $"{error}\n{e}", true);

        internal static Character? FindMatchingCharacter(
            string[] args, bool ignoreRemotePlayers = false, Client? allowedRemotePlayer = null, bool botsOnly = false)
        {
            if (args.Length == 0) { return null; }
            var name = string.Join(' ', args);
            var all = Character.CharacterList.Where(c => !botsOnly || c.IsBot).ToList();
            return all.Find(c => c.Name.Equals(name, StringComparison.OrdinalIgnoreCase))
                ?? all.Find(c => c.Name.Equals(args[0], StringComparison.OrdinalIgnoreCase));
        }
    }
}

namespace Barotrauma.Networking
{
    public interface IWriteMessage
    {
        void WriteBoolean(bool val);
        void WriteByte(byte val);
        void WriteUInt16(ushort val);
        void WriteInt32(int val);
        void WriteUInt32(uint val);
        void WriteSingle(float val);
        void WriteDouble(double val);
        void WriteString(string val);
        void WriteRangedInteger(int val, int min, int max);
        void WritePadBits();
    }

    // Messages written by hand into the server's own are not sent: its protocol is written by the engine alone.
    public enum ServerNetSegment { SyncIds, ChatMessage, Vote, ClientList, EntityPosition, EntityEvent, EntityEventInitial }

    public readonly ref struct SegmentTableWriter<T> where T : struct
    {
        public void StartNewSegment(T value) { }
    }

    public class OrderChatMessage
    {
        public static void WriteOrder(IWriteMessage msg, Order order, Entity? targetCharacter, bool isNewOrder) { }
    }

    public interface IReadMessage
    {
        bool ReadBoolean();
        byte ReadByte();
        ushort ReadUInt16();
        int ReadInt32();
        uint ReadUInt32();
        float ReadSingle();
        double ReadDouble();
        string ReadString();
    }

    /// <summary>A message whose bits the simulation's side writes and reads (<c>network.rs</c>).</summary>
    internal sealed class Message(int number) : IWriteMessage, IReadMessage
    {
        internal readonly int Number = number;

        private void Put(string what, object value) => Sim.Ask("message.write", Number, what, value);
        private double Take(string what) => Sim.Ask("message.read", Number, what) is double number ? number : 0;

        public void WriteBoolean(bool val) => Put("Boolean", val);
        public void WriteByte(byte val) => Put("Byte", val);
        public void WriteUInt16(ushort val) => Put("UInt16", val);
        public void WriteInt32(int val) => Put("Int32", val);
        public void WriteUInt32(uint val) => Put("UInt32", val);
        public void WriteSingle(float val) => Put("Single", val);
        public void WriteDouble(double val) => Put("Double", val);
        public void WriteString(string val) => Put("String", val);
        public void WritePadBits() => Put("PadBits", 0);
        /// <summary>As few bits as the range needs, the lowest first.</summary>
        public void WriteRangedInteger(int val, int min, int max)
        {
            var (range, left) = ((uint)(max - min), (uint)(val - min));
            for (; range > 0; range >>= 1, left >>= 1) { WriteBoolean((left & 1) != 0); }
        }

        public bool ReadBoolean() => Sim.Flag(Sim.Ask("message.read", Number, "Boolean"));
        public byte ReadByte() => (byte)Take("Byte");
        public ushort ReadUInt16() => (ushort)Take("UInt16");
        public int ReadInt32() => (int)Take("Int32");
        public uint ReadUInt32() => (uint)Take("UInt32");
        public float ReadSingle() => (float)Take("Single");
        public double ReadDouble() => Take("Double");
        public string ReadString() => Sim.Text(Sim.Ask("message.read", Number, "String"));
    }

    public abstract class NetworkConnection { }

    internal sealed class Connection(Client of) : NetworkConnection
    {
        internal readonly Client Of = of;
    }

    /// <summary>A player on the server.</summary>
    public class Client
    {
        private static readonly Dictionary<byte, Client> known = new();

        public string Name = "";
        public readonly byte SessionId;
        public LanguageIdentifier Language = TextManager.DefaultLanguage;
        internal bool IsOwner;
        private ClientPermissions permissions;
        private object? character;

        private Client(byte id)
        {
            SessionId = id;
            Connection = new Connection(this);
        }

        public NetworkConnection Connection { get; }
        public ClientPermissions Permissions => permissions;
        public Character? Character
        {
            get => Sim.Of<Character>(character);
            set => Sim.Ask("client.control", SessionId, value?.Thing);
        }

        public bool HasPermission(ClientPermissions permission) => (permissions & permission) == permission;

        internal static Client? At(object? id) => id is double number ? known.GetValueOrDefault((byte)number) : null;

        /// <summary>Everybody who is there: (number, name, permissions, owner, character).</summary>
        internal static List<Client> Read(object?[] all)
        {
            var clients = new List<Client>();
            foreach (object?[] now in all.Cast<object?[]>())
            {
                var id = (byte)Sim.Number(now[0]);
                if (!known.TryGetValue(id, out var client)) { known[id] = client = new(id); }
                client.Name = Sim.Text(now[1]);
                client.permissions = (ClientPermissions)(int)Sim.Number(now[2]);
                client.IsOwner = Sim.Flag(now[3]);
                client.character = now[4];
                clients.Add(client);
            }
            return clients;
        }
    }

    public abstract class NetworkMember
    {
        internal List<Client> Clients = [];

        public abstract bool IsServer { get; }
        public abstract bool IsClient { get; }
        public IReadOnlyList<Client> ConnectedClients => Clients;
        /// <summary>Mods run only in rounds.</summary>
        public bool GameStarted => true;

        public virtual void AddChatMessage(ChatMessage message) => message.Send(null);
    }

    public class GameClient : NetworkMember
    {
        internal object? Me;
        public ChatBox ChatBox { get; } = new();

        public override bool IsServer => false;
        public override bool IsClient => true;
        public Client? MyClient => Client.At(Me);
        public bool IsServerOwner => MyClient?.IsOwner ?? false;
        public bool HasPermission(ClientPermissions permission) => MyClient?.HasPermission(permission) ?? false;
        public void SendConsoleCommand(string command) => Sim.Ask("client.command", command);
    }

    public class GameServer : NetworkMember
    {
        public override bool IsServer => true;
        public override bool IsClient => false;

        public void SendDirectChatMessage(ChatMessage msg, Client recipient) => msg.Send(recipient);
        public void SetClientCharacter(Client client, Character? newCharacter) => client.Character = newCharacter;
    }

    public class ChatMessage
    {
        public string Text;
        public ChatMessageType Type;
        public readonly string SenderName;
        public readonly Entity? Sender;
        public Character? SenderCharacter => Sender as Character;
        private Color? color;

        protected ChatMessage(
            string senderName, string text, ChatMessageType type, Entity? sender, Client? senderClient,
            PlayerConnectionChangeType changeType = PlayerConnectionChangeType.None, Color? textColor = null) =>
            (SenderName, Text, Type, Sender, color) = (senderName, text, type, sender, textColor);

        public ushort NetStateID { get; set; }

        public Color Color
        {
            get => color ?? Color.White;
            set => color = value;
        }

        public static ChatMessage Create(
            string senderName, string text, ChatMessageType type, Entity? sender, Client? client = null,
            PlayerConnectionChangeType changeType = PlayerConnectionChangeType.None, Color? textColor = null) =>
            new(senderName, text, type, sender, client, changeType, textColor);

        /// <summary>Whether somebody wears a radio that works.</summary>
        public static bool CanUseRadio(Character? sender, bool ignoreJamming = false) =>
            sender is not null && Sim.Flag(Sim.Ask("character.is", sender.Thing, "on_radio"));

        internal void Send(Client? to)
        {
            object?[]? parts = color is { } c ? [c.R, c.G, c.B, c.A] : null;
            Sim.Ask("chat", SenderName, Text, Type, parts, to?.SessionId);
        }
    }

    public class ServerLog
    {
        public enum MessageType
        {
            Chat, ItemInteraction, Inventory, Attack, Spawning, Wiring, ServerMessage, ConsoleUsage, Money, DoSProtection,
            Karma, Talent, Traitors, Error,
        }
    }
}
