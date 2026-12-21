in flight:

rewrite tools/sprites in rust


todo:

I want to define a way to render each room type in our data set as a square grid of tiles. All rooms will have the following constraints:
- square, configurable size (all rooms are the same size, just that what that size is should be an easy to find constant), go with 10x10 for now; the outer edge will be walls, so the interior 8x8 area is floor
- the outer edge will be walls, rendered from the wall textures
- the inner area will be floors, rendered from the floor textures
- the interior will be filled with some random assortment of "thing" sprites
- textures and things will be chosen based on the tags, so they are appropriate for the room
- floors and walls will be a single choice each per room, but there may be multiple kinds of things in a room
- there will be 1 to 4 doors per room; different room types may have a fixed or a random number of doors in some constraint (e.g. this room type might have 2-3 doors); this means we have to update data for number of doors for each room type
- room generation types (see below) may put additional constraints on the doors (e.g. exactly 2 doors opposite each other for a hallway)
- doors are on the edges in the middle of their walls, and are 2 cells wide
- all interior floor spaces, and the interior of doors, must be reachable from every other such space without colliding with a wall or a thing; i.e. the whole interior area is pathable for future movable sprites (e.g. players, monsters)

I want to establish some different "styles" of rooms that govern how the interior space is layed out. Some styles I'm considering:
- open = the entire 8x8 interior area is floor, with some random arrangement of things, e.g. junkyard, storage closet
- open with grid = as open, but the interior things are more organized in a grid shape, e.g. flower pots, banquiet table with chairs, graveyard with gravestones
- hallway = a straight path between all the doors is floor, either 2 or 4 or 6 wide, but the remainder of the open space is instead wall, or some thing that represents continguous unpathable area, e.g. a bridge over an infinite black pit, a bridge over water, a hallway with walls and candles on the walls

There may be more variations on generation type that I will think of in the future, so this should be at least somewhat extensible. Room types in the data set will need to include a reference to their generator type, and any relevant parameters (e.g. width of hallway, desired type of non-floor blocker texture or thing)

If some of our rooms would require new textures or things to cover gaps in our current list of sprites the plan can include generating new sprites.

For testing this we can replace our current test graphics with code that will pick a random room type and generate a new instance of the room.


I want to define a world / map / game board system. We're going to follow the general policy of our reference material (Betrayal and House on the Hill) with 3 floors: baseement, ground floor, second floor. The map will be composed of square tiles that get assembled into the floors. The ground floor starts with a front door and staircase, and the second floor starts with it's launding. The basement doesn't start out with any tiles, but gets it's first one based on how the players find an event that leads there. We won't worry about events yet, so the basement might just be entirely unreachable in this first version of the map.


render individual rooms
randomly generate arrangements of doors, paths through the room
