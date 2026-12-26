// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

// Services whose work the engine does not do yet: a plugin that asks for one still starts, and is told once what will not happen.

using System;
using System.Collections.Generic;
using System.Xml.Linq;
using Barotrauma.Networking;
using Microsoft.Xna.Framework;

namespace Barotrauma
{
    /// <summary>What events are made of.</summary>
    public abstract class EventAction;
    /// <summary>What a bot is about to do.</summary>
    public abstract class AIObjective;
    public class AIObjectiveManager;

    public delegate void PluginOnCharacterCreated(Character character);
    public delegate void PluginOnItemReplacedDelegate(Item oldItem, Item newItem);
    public delegate void PluginMultiplayerRoundStartedDelegate(GameSession gameSession);
#if CLIENT
    public delegate void PluginCrewChangedDelegate(Character character, bool isAdded);
    public delegate bool PluginHandleEscapeKeyDelegate();
#else
    public delegate void PluginClientJoinedRoundDelegate(Client client);
    public delegate void PluginClientDisconnectedDelegate(Client client);
#endif
}

namespace Barotrauma.Networking
{
    public interface INetSerializableStruct;
}

namespace Barotrauma.Plugins
{
    // --- effects ---

    public readonly record struct StatusEffectParams(
        float DeltaTime, Entity Entity, IReadOnlyList<ISerializableEntity> Targets, Vector2? WorldPosition);
    public interface IStatusEffectAction
    {
        void Apply(StatusEffectParams effectParams);
    }
    public interface IStatusEffectActionFactory
    {
        bool SupportsElement(XElement element);
        IStatusEffectAction Create(StatusEffect statusEffect, XElement element);
    }
    public class StatusEffectActionFactory(string elementName, Func<StatusEffect, XElement, IStatusEffectAction> createFunc) : IStatusEffectActionFactory
    {
        public string ElementName { get; private set; } = elementName;
        public bool SupportsElement(XElement element) => element.Name.LocalName.Equals(ElementName, StringComparison.OrdinalIgnoreCase);
        public IStatusEffectAction Create(StatusEffect statusEffect, XElement element) => createFunc(statusEffect, element);
    }
    public interface IStatusEffectService : IPluginService
    {
        void RegisterAction(IStatusEffectActionFactory actionFactory);
    }

    // --- events, content, orders ---

    public interface IEventActionRegistrar : IPluginService
    {
        void RegisterEventAction<T>() where T : EventAction;
        void RegisterEventActions(params Type[] types);
        void RegisterAllEventActions();
    }
    public interface IContentFileRegistrar : IPluginService
    {
        void RegisterContentFile<T>() where T : ContentFile;
    }
    public interface IOrderObjectiveFactory
    {
        AIObjective? CreateObjectiveFromOrder(AIObjectiveManager objectiveManager, Order order, Character character, float priorityModifier);
    }
    public interface IAIObjectiveRegistrar : IPluginService
    {
        void RegisterObjectiveFactory(IOrderObjectiveFactory factory);
    }

    // --- the network ---

    public delegate void ClientNetworkHandlerDelegate<in T>(T data) where T : INetSerializableStruct;
    public delegate void ServerNetworkHandlerDelegate<in T>(T data, Client client) where T : INetSerializableStruct;
    public delegate void EntityEventClientReadDelegate<in T>(T entity, IReadMessage msg, float sendingTime) where T : INetSerializable;
    public delegate void EntityEventServerReadDelegate<in T>(T entity, IReadMessage msg, Client client) where T : INetSerializable;
    public delegate void EntityEventClientWriteDelegate<in T>(T entity, IWriteMessage msg, NetEntityEvent.IData? extraData) where T : INetSerializable;
    public delegate void EntityEventServerWriteDelegate<in T>(T entity, IWriteMessage msg, Client client, NetEntityEvent.IData? extraData) where T : INetSerializable;

    public interface ICustomSerializable<in T> where T : IClientSerializable, IServerSerializable
    {
#if CLIENT
        void ClientWrite(T entity, IWriteMessage msg, NetEntityEvent.IData? extraData);
        void ClientRead(T entity, IReadMessage msg, float sendingTime);
#else
        void ServerWrite(T entity, IWriteMessage msg, Client client, NetEntityEvent.IData? extraData);
        void ServerRead(T entity, IReadMessage msg, Client client);
#endif
    }

    [AttributeUsage(AttributeTargets.Method)]
    public class NetworkHandlerAttribute<T>(T header) : Attribute where T : Enum
    {
        public readonly T Header = header;
    }

    public interface IGameNetwork : IPluginService
    {
        void RegisterNetworkHeaders<TEnum>() where TEnum : Enum;
        void RegisterAllStaticHandlers();
        void RegisterHandlers<T>(T module);
        void CreateEntityEvent<T>(T serializable, NetEntityEvent.IData? data) where T : INetSerializable;
        void CreateVanillaEntityEvent<T>(T serializable, NetEntityEvent.IData? data) where T : INetSerializable;
        void RegisterCustomEntityEventHandler<T>(ICustomSerializable<T> handler) where T : IClientSerializable, IServerSerializable;
#if CLIENT
        void RegisterEntityClientWrite<T>(EntityEventClientWriteDelegate<T> handler) where T : IClientSerializable;
        void RegisterEntityClientRead<T>(EntityEventClientReadDelegate<T> handler) where T : IServerSerializable;
        void RegisterHandler<TEnum, TData>(TEnum header, ClientNetworkHandlerDelegate<TData> handler) where TEnum : Enum where TData : INetSerializableStruct;
        void Send<TEnum, TData>(TEnum header, TData data) where TEnum : Enum where TData : INetSerializableStruct;
#else
        void RegisterEntityServerWrite<T>(EntityEventServerWriteDelegate<T> handler) where T : IServerSerializable;
        void RegisterEntityServerRead<T>(EntityEventServerReadDelegate<T> handler) where T : IClientSerializable;
        void RegisterHandler<TEnum, TData>(TEnum header, ServerNetworkHandlerDelegate<TData> handler) where TEnum : Enum where TData : INetSerializableStruct;
        void Broadcast<TEnum, TData>(TEnum header, TData data) where TEnum : Enum where TData : INetSerializableStruct;
        void SendToClient<TEnum, TData>(Client client, TEnum header, TData data) where TEnum : Enum where TData : INetSerializableStruct;
#endif
    }

    /// <summary>All of these in one object. Alone nothing has to travel, so the network says nothing then.</summary>
    internal sealed class Unfinished(PluginServices of) :
        IStatusEffectService, IEventActionRegistrar, IContentFileRegistrar, IAIObjectiveRegistrar, IGameNetwork
    {
        private readonly HashSet<string> told = [];

        private void Tell(string what)
        {
            if (told.Add(what)) { of.AddWarning($"Abyssal does not have {what} of plugins yet"); }
        }
        private void Online()
        {
            if (GameMain.NetworkMember is not null) { Tell("messages"); }
        }

        public void RegisterAction(IStatusEffectActionFactory actionFactory) => Tell("status effects");
        public void RegisterEventAction<T>() where T : EventAction => Tell("event actions");
        public void RegisterEventActions(params Type[] types) => Tell("event actions");
        public void RegisterAllEventActions() => Tell("event actions");
        public void RegisterContentFile<T>() where T : ContentFile => Tell("content types");
        public void RegisterObjectiveFactory(IOrderObjectiveFactory factory) => Tell("objectives of bots");

        public void RegisterNetworkHeaders<TEnum>() where TEnum : Enum => Online();
        public void RegisterAllStaticHandlers() => Online();
        public void RegisterHandlers<T>(T module) => Online();
        public void CreateEntityEvent<T>(T serializable, NetEntityEvent.IData? data) where T : INetSerializable => Online();
        public void CreateVanillaEntityEvent<T>(T serializable, NetEntityEvent.IData? data) where T : INetSerializable => Online();
        public void RegisterCustomEntityEventHandler<T>(ICustomSerializable<T> handler) where T : IClientSerializable, IServerSerializable => Online();
#if CLIENT
        public void RegisterEntityClientWrite<T>(EntityEventClientWriteDelegate<T> handler) where T : IClientSerializable => Online();
        public void RegisterEntityClientRead<T>(EntityEventClientReadDelegate<T> handler) where T : IServerSerializable => Online();
        public void RegisterHandler<TEnum, TData>(TEnum header, ClientNetworkHandlerDelegate<TData> handler) where TEnum : Enum where TData : INetSerializableStruct => Online();
        public void Send<TEnum, TData>(TEnum header, TData data) where TEnum : Enum where TData : INetSerializableStruct => Online();
#else
        public void RegisterEntityServerWrite<T>(EntityEventServerWriteDelegate<T> handler) where T : IServerSerializable => Online();
        public void RegisterEntityServerRead<T>(EntityEventServerReadDelegate<T> handler) where T : IClientSerializable => Online();
        public void RegisterHandler<TEnum, TData>(TEnum header, ServerNetworkHandlerDelegate<TData> handler) where TEnum : Enum where TData : INetSerializableStruct => Online();
        public void Broadcast<TEnum, TData>(TEnum header, TData data) where TEnum : Enum where TData : INetSerializableStruct => Online();
        public void SendToClient<TEnum, TData>(Client client, TEnum header, TData data) where TEnum : Enum where TData : INetSerializableStruct => Online();
#endif
    }
}
