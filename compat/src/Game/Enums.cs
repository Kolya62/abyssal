// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

// Enumerations of the game's interface. Their numbers are built into mods, so they have to be these.

using System;

namespace Barotrauma
{
    public enum ActionType
    {
        Always = 0, OnPicked = 1, OnUse = 2, OnSecondaryUse = 3, OnWearing = 4, OnContaining = 5, OnContained = 6,
        OnNotContained = 7, OnActive = 8, OnFailure = 9, OnBroken = 10, OnDeath = OnBroken, OnFire = 11, InWater = 12,
        NotInWater = 13, OnImpact = 14, OnEating = 15, OnDamaged = 16, OnSevered = 17, OnProduceSpawned = 18,
        OnOpen = 19, OnClose = 20, OnSpawn = 21, OnSuccess = 22, OnAbility = 23, OnInserted = 24, OnRemoved = 25,
        OnDeconstructing = 26, OnDeconstructed = 27, Undefined = 28, OnEquippedAsProsthetic = 29, OnTreatment = 30,
        OnLatched = 31,
    }

    public enum LimbType
    {
        None, LeftHand, RightHand, LeftArm, RightArm, LeftForearm, RightForearm, LeftLeg, RightLeg, LeftFoot,
        RightFoot, Head, Torso, Tail, Legs, RightThigh, LeftThigh, Waist, Jaw,
    }

    [Flags]
    public enum InvSlotType
    {
        None = 0, Any = 1, RightHand = 2, LeftHand = 4, Head = 8, InnerClothes = 16, OuterClothes = 32, Headset = 64,
        Card = 128, Bag = 256, HealthInterface = 512, RightHandProsthetic = 1024, LeftHandProsthetic = 2048,
        RightLegProsthetic = 4096, LeftLegProsthetic = 8192,
    }

    public enum CauseOfDeathType { Unknown, Pressure, Suffocation, Drowning, Affliction, Disconnected, None }

    public enum CharacterTeamType { None = 0, Team1 = 1, Team2 = 2, FriendlyNPC = 3 }

    [Flags]
    public enum AbilityFlags
    {
        None = 0, MustWalk = 0x1, ImmuneToPressure = 0x2, IgnoredByEnemyAI = 0x4, MoveNormallyWhileDragging = 0x8,
        CanTinker = 0x10, CanTinkerFabricatorsAndDeconstructors = 0x20, TinkeringPowersDevices = 0x40,
        GainSkillPastMaximum = 0x80, RetainExperienceForNewCharacter = 0x100, AllowSecondOrderedTarget = 0x200,
        AlwaysStayConscious = 0x400, CanNotDieToAfflictions = 0x800,
    }

    public enum NumberType { Int, Float }

    public enum Anchor
    {
        TopLeft, TopCenter, TopRight, CenterLeft, Center, CenterRight, BottomLeft, BottomCenter, BottomRight,
    }

    public enum Pivot
    {
        TopLeft, TopCenter, TopRight, CenterLeft, Center, CenterRight, BottomLeft, BottomCenter, BottomRight,
    }

    public enum ScaleBasis { Normal, BothWidth, BothHeight, Smallest, Largest }
}

namespace Barotrauma.Networking
{
    public enum ChatMessageType
    {
        Default = 0, Error = 1, Dead = 2, Server = 3, Radio = 4, Private = 5, Console = 6, MessageBox = 7, Order = 8,
        ServerLog = 9, ServerMessageBox = 10, ServerMessageBoxInGame = 11, Team = 12, BlockedBySpamFilter = 13,
    }

    public enum PlayerConnectionChangeType { None = 0, Joined = 1, Kicked = 2, Disconnected = 3, Banned = 4 }

    [Flags]
    public enum ClientPermissions
    {
        None = 0x0, ManageRound = 0x1, Kick = 0x2, Ban = 0x4, Unban = 0x8, SelectSub = 0x10, SelectMode = 0x20,
        ManageCampaign = 0x40, ConsoleCommands = 0x80, ServerLog = 0x100, ManageSettings = 0x200,
        ManagePermissions = 0x400, KarmaImmunity = 0x800, ManageMoney = 0x1000, SellInventoryItems = 0x2000,
        SellSubItems = 0x4000, ManageMap = 0x8000, ManageHires = 0x10000, ManageBotTalents = 0x20000,
        SpamImmunity = 0x40000, All = 0x7FFFF,
    }
}
