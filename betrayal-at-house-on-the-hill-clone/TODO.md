in flight:



todo:

I want to implement an mob system. There will eventually be some mobs that are player-controlled, i.e. player characters. There will be some mobs that are monsters. Mobs have positions tracked in two ways: they are always in some room. Turn-based movement mechanics will control how they move between rooms. The exact mechanics come later, we won't worry about that or turns for now, just tracking which room they are in. Within a room, they have some position on a tile. Mobs will probably all have a floorprint of 1x1, and most be on unoccupied floors or open doors.

We will need to ensure that all regions are linked together. We should ensure that the initial basement, ground floor, and second floor all contain a stair case that can be used to teleport between floors. Appropriate tiles on that thing can be treated as teleporters to the appropriate tile on the other thing on the other floor. e.g. mob is allowed to move onto the staircase thing, and then when they hit an appropriate tile on that stair case they teleport to the other staircase. A similar arrangement should be used between one of the doors on the ground floor and the grounds. One door on each of grounds and ground floor should be considered occupied already, and will be a similar teleport mechanism.

To ensure appropriate level building we should also ensure that the first random tile on each floor should have at least 2 doors. If the generated room would have fewer than 2 doors just redraw until we succeed.

For testing purposes let's imlement a single test mob that will be player controlled. We should place that randomly on one of the initially placed tiles.

Left-clicking anywhere on any placed room should find the nearest valid tile that could contain the player mob, compute the shortest distance betwene those points, and then start animating the mob towards that location.

The mob in motion will be in either one of two states: entirely on a tile, or animating between two tiles. It will only be allowed to move in cardinal directions betwene open tiles.

So the goal here is that we can:
- see a placeholder player on the game board
- move that player around by left clicking on the existing placed rooms
- reach any open tile on any floor, since our room generation constraints should ensure that all floor tiles are reachable


characters, both in-game and portrait art


pathing, move characters through rooms


idle animations while standing, and idle movement wandering around the room they're in